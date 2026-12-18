// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A crawler that goes everywhere a person goes in a running Tonalité, audits what they meet on the way, and tries to
// break it: by load, and by a monkey doing random real things on every page, a seed making each run repeatable.
//
//   node scripts/crawl.mjs <base-url> <out-dir> [--under FOLDER] [--photos N] [--workers N] [--seconds N] [--seed N]
//        [--stages pages,states,editor,load,monkey] [--monkey SECONDS] [--seeds 1,2,3] [--episode N]
//   node scripts/crawl.mjs <base-url> <out-dir> --replay <failure.json>
//
// Run from web/ inside the dev container with --network host, against `./dev/serve` over copies (it saves edits:
// sidecars are written beside the photos it opens; timelines are made, cut and undone). Nothing is exported to Immich,
// signed out, or deleted outside a timeline the crawl made. With `--pid container:<the server's container>` the
// server's own process is watched too (its memory); without, only its answers.
//
// Stages (--stages; by default every one, the monkey when --monkey gives it time):
// 1. pages: every same-origin page reachable from `/`, the videos' pages and the glossary's, and the error pages, on a
//    phone (touch; upright and on its side), a desktop (1440 × 900) and a wide screen (2560 × 1440).
// 2. states: on each, what opens: Home's zones, the Photos page's folders and Recent, every section of Settings and its
//    models, a stand-in phone paired as the device smokes pair one, Videos' list, a clip, Takes and Develop, the
//    timeline page's + menu, waiting area, Transform, title editor, settings, History and Export, Send footage, the
//    glossary and the ⓘ popovers; each audited.
// 3. editor: up to --photos editable files walked through the file browser's own API, the editor per photo: time to
//    the first picture, every section opened, every slider moved by keyboard, every choice tried, undo and redo in
//    bursts, the next photo opened before the last one settled.
// 4. load: --workers browsers at once opening photos and moving sliders for --seconds, the server's answers timed
//    (p50, p95, max) and every 4xx/5xx counted.
// 5. monkey: --monkey seconds shared between --seeds (default the --seed and the two after it), in episodes of
//    --episode actions (default 40), each on a device and page the seed draws: clicks, taps, long presses, drags,
//    typing (long, empty, emoji, right-to-left, odd names), keys, scrolling, resizing and turning, back, forward and
//    reload, two tabs on one timeline; on a timeline, trims, moves, cuts, removals and undo in bursts. After every
//    action the invariants: no page error, console error, 5xx or unexpected 4xx; no request waiting 30 s; nothing
//    sideways at 390 px; no control at zero size or off screen; the server up and its memory not climbing; and, now
//    and then, Undo after N actions back to where it began and a reload showing the same saved state. Each breach is
//    written to failures/ with its seed and steps; `--replay` plays one again and says whether it still breaks.
// On every page and state: accessible names, target sizes (WCAG 2.2 2.5.8: 24 px; 44 px recommended), text contrast
// (WCAG 1.4.3), text under 12 px, keyboard reach and visible focus, sideways scrolling at 390 px, jargon, and help
// paragraphs over 40 words. Writes report.json, report.md and screenshots to <out-dir>.
import { chromium } from 'playwright';
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import * as monkey from './crawl-monkey.mjs';

const args = process.argv.slice(2);
const [base, out] = args.filter((a, i) => !a.startsWith('--') && !args[i - 1]?.startsWith('--'));
if (!base || !out) throw new Error('usage: crawl.mjs <base-url> <out-dir> [--photos N] [--workers N] [--seconds N] [--seed N] [--stages …] [--monkey SECONDS] [--seeds a,b] [--replay FILE]');
const text = (name, d) => {
	const i = args.indexOf(`--${name}`);
	return i >= 0 ? args[i + 1] : d;
};
const opt = (name, d) => Number(text(name, d));
const PHOTOS = opt('photos', 6);
/** Only photos under this folder of each root (a folder of copies: the crawl saves edits). */
const UNDER = text('under', '');
const WORKERS = opt('workers', 4);
const SECONDS = opt('seconds', 120);
let seed = opt('seed', 1);
const rand = () => ((seed = (seed * 1103515245 + 12345) % 2 ** 31) / 2 ** 31);
const pick = (a) => a[Math.floor(rand() * a.length)];
const MONKEY = opt('monkey', 0);
const SEEDS = text('seeds', '') ? text('seeds').split(',').map(Number) : [seed, seed + 1, seed + 2];
const EPISODE = opt('episode', 40);
const REPLAY = text('replay', '');
const VERBOSE = args.includes('--verbose');
const STAGES = new Set(text('stages', `pages,states,editor,load${MONKEY > 0 ? ',monkey' : ''}`).split(','));
mkdirSync(`${out}/shots`, { recursive: true });

const GPU = ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ headless: true, args: GPU });
const WIDE = { width: 1440, height: 900 };
/** A phone, as a phone is: touch, a coarse pointer, 3× pixels; upright and on its side. */
const PHONE = { viewport: { width: 390, height: 844 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 };
const LANDSCAPE = { viewport: { width: 844, height: 390 }, isMobile: true, hasTouch: true, deviceScaleFactor: 3 };
/** The four devices every page is seen on. */
const DEVICES = {
	phone: PHONE,
	landscape: LANDSCAPE,
	desktop: { viewport: WIDE },
	wide: { viewport: { width: 2560, height: 1440 } }
};
/** Never clicked: they lose work, leave, or write outside the copies. */
const DANGER = /remove|delete|sign out|reset all|discard|forget|import|upload|send to immich|to immich|choose file|export/i;

const report = { base, started: new Date().toISOString(), stages: [...STAGES], pages: [], states: [], photos: [], editor: [], load: null, monkey: null, problems: [], audits: [] };
const problem = (where, kind, detail) => report.problems.push({ where, kind, detail: String(detail).slice(0, 400) });
/** The server's capabilities, and what the crawl made or found to visit: a clip, a timeline, photos opened. */
let caps = { modules: [] };
const has = (m) => caps.modules?.includes(m);
const json = { 'content-type': 'application/json' };
/** Errors a page throws or logs, answers it didn't expect, and requests that fail, while `where` is current. On an
 *  error page the 404 that made it is expected. */
function watch(page, where) {
	const w = { where, errorPage: false };
	page.on('pageerror', (e) => problem(w.where, 'page error', e.message));
	page.on('console', (m) => {
		if (m.type() === 'error' && !/WebGPU unavailable|401 \(Unauthorized\)|the server responded with a status of 4\d\d/.test(m.text()) && !(w.errorPage && /Not found/.test(m.text()))) problem(w.where, 'console error', m.text());
	});
	page.on('response', (r) => {
		const path = r.url().replace(base, '');
		if (r.status() >= 500) problem(w.where, `HTTP ${r.status()}`, `${r.request().method()} ${path}`);
		else if (r.status() >= 400 && r.url().startsWith(base) && !monkey.expected4xx(r.request().method(), path, r.status(), { errorPage: w.errorPage })) problem(w.where, `HTTP ${r.status()}`, `${r.request().method()} ${path}`);
	});
	page.on('requestfailed', (r) => {
		const f = r.failure()?.errorText ?? '';
		if (!/ERR_ABORTED|NS_BINDING_ABORTED/.test(f)) problem(w.where, 'request failed', `${r.url().replace(base, '')}: ${f}`);
	});
	return (now, errorPage = false) => {
		w.where = now;
		w.errorPage = errorPage;
	};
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

/** Pages that should answer with an error page a person can read: an address that isn't a page, and ids not here. */
const ERROR_PAGES = ['/no-such-page', `/edit/${'0'.repeat(40)}`, `/videos/${'0'.repeat(40)}`, '/videos/timelines/no-such-timeline', '/help/glossary/no-such-term', '/pick/no-such-token'];
const isErrorPage = (path) => ERROR_PAGES.some((p) => path.startsWith(p));

/** Where to start: the pages of every module this server has, a clip's page, and a timeline made for the crawl (two
 *  films in it), so the rebuilt timeline page is reached even on a fresh server. */
const places = { pages: ['/', '/photos', '/settings', '/setup', '/help/glossary', '/help/stocks'], clip: null, timeline: null, photos: [] };
async function discover(request) {
	caps = await (await request.get(`${base}/api/capabilities`)).json().catch(() => ({ modules: [] }));
	if (has('video')) {
		places.pages.push('/videos');
		if (caps.push) places.pages.push('/send');
		// The server reads its films only when asked (scripts/video-library.mjs): the scan on, as the Videos page's
		// checkbox turns it on.
		await request.put(`${base}/api/video/library`, { data: { scan: true } }).catch(() => {});
		for (let i = 0; i < 240; i++) {
			const l = await (await request.get(`${base}/api/video/library`)).json().catch(() => ({}));
			if (!l.scanning && l.known >= 1) break;
			await new Promise((r) => setTimeout(r, 500));
		}
		const clips = (await (await request.get(`${base}/api/video/clips`)).json().catch(() => ({ clips: [] }))).clips ?? [];
		if (clips.length) {
			places.clip = clips[0].key;
			places.pages.push(`/videos/${clips[0].key}`);
		}
		if (has('video-editor') && clips.length) {
			const list = (await (await request.get(`${base}/api/video/timelines`)).json()).timelines ?? [];
			let t = list.find((s) => s.name === 'Crawl cut');
			if (!t) t = await (await request.post(`${base}/api/video/timelines`, { data: { name: 'Crawl cut' } })).json();
			// Each run (and each replay) starts from the same two clips, whatever the last one left.
			const { timeline, head } = await (await request.get(`${base}/api/video/timelines/${t.id}`)).json();
			const items = clips.slice(0, 2).map((c) => ({ key: c.key, in_s: 0, out_s: Math.min(2, c.duration) }));
			await request.put(`${base}/api/video/timelines/${t.id}`, { headers: { 'if-match': `"${head}"` }, data: { ...timeline, width: 1280, height: 720, fps_num: 30, fps_den: 1, items, audio: [], overlays: [] } });
			places.timeline = t.id;
			places.pages.push(`/videos/timelines/${t.id}`);
		}
	}
	return places;
}

async function crawlPages(viewport, tag) {
	const ctx = await browser.newContext(viewport.viewport ? viewport : { viewport });
	const page = await ctx.newPage();
	const at = watch(page, '/');
	const queue = [...places.pages, ...ERROR_PAGES];
	const done = new Set();
	let terms = 0;
	while (queue.length) {
		const path = queue.shift();
		if (done.has(path) || done.size > 60) continue;
		// A few of the glossary's entries: they are one page drawn many times.
		if (/^\/help\/glossary\/[^/]+$/.test(path) && !isErrorPage(path) && terms++ >= 3) continue;
		done.add(path);
		at(`${path} (${tag})`, isErrorPage(path));
		const t0 = Date.now();
		const resp = await page.goto(base + path, { waitUntil: 'load' }).catch((e) => problem(path, 'navigation', e.message));
		await page.waitForTimeout(1500);
		report.pages.push({ path, viewport: tag, status: resp?.status(), landed: page.url().replace(base, ''), ms: Date.now() - t0 });
		// An error page says what went wrong and offers a way on.
		if (isErrorPage(path)) {
			const said = await page.evaluate(() => ({ words: document.body.innerText.trim().length, links: document.querySelectorAll('a[href]').length }));
			if (said.words < 10) problem(`${path} (${tag})`, 'blank error page', `${said.words} characters of text`);
			else if (!said.links) problem(`${path} (${tag})`, 'error page with no way on', 'no link back');
		}
		await audit(page, `${path} (${tag})`, `page${path.replace(/\W+/g, '_').slice(0, 60)}-${tag}`);
		for (const href of await page.$$eval('a[href]', (as) => as.map((a) => a.getAttribute('href')))) {
			if (href && href.startsWith('/') && !href.startsWith('/edit/') && !href.startsWith('/api/') && !href.includes('?') && !done.has(href)) queue.push(href.split('#')[0]);
		}
	}
	await ctx.close();
}
// ------------------------------------------------------------------------------------------------ 3. photos

async function findPhotos(request) {
	const found = [];
	const roots = await (await request.get(`${base}/api/folders`)).json();
	for (const root of roots) {
		const dirs = [UNDER];
		while (dirs.length && found.length < PHOTOS * 3) {
			const dir = dirs.shift();
			const r = await request.get(`${base}/api/folders/${root.index}/list?dir=${encodeURIComponent(dir)}`);
			if (!r.ok()) {
				if (r.status() === 404 && dir === UNDER) continue; // a root without the crawl's folder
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
			if (tag === 'desktop') await audit(page, `editor: ${where}`, `editor-${report.editor.length}-${tag}`);
			const t0 = Date.now();
			if (tag === 'desktop') row.tried = await exerciseSections(page, where);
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

// ------------------------------------------------------------------------------------------------ 2. states

/** Controls that open something over the page: menus, sheets, popovers, the ⓘ. */
const OPENS = /^(what is |history$|timeline settings$|edit clip$|transform the clip$|select$|shortcuts|keyboard shortcuts|rename$|exports$|import$|timeline$|more|recent|show |options)/i;

/** Each control on the page that opens something: opened, audited where it stands, closed again. */
async function openEach(page, where, tag, at, limit = 14) {
	const found = await page.evaluate((src) => {
		const opens = new RegExp(src, 'i');
		const seen = new Map();
		const out = [];
		for (const el of document.querySelectorAll('button, summary, [role=button]')) {
			const r = el.getBoundingClientRect();
			if (!r.width || !r.height || el.disabled || el.closest('[aria-hidden=true],[inert]')) continue;
			const name = (el.getAttribute('aria-label') || el.textContent || '').trim().replace(/\s+/g, ' ');
			const opener = el.hasAttribute('aria-haspopup') || el.getAttribute('aria-expanded') === 'false' || el.tagName === 'SUMMARY' || opens.test(name);
			if (!opener || !name) continue;
			const nth = seen.get(name) ?? 0;
			seen.set(name, nth + 1);
			if (nth < 2) out.push({ name, nth });
		}
		return out;
	}, OPENS.source);
	let opened = 0;
	for (const { name, nth } of found.slice(0, limit)) {
		if (DANGER.test(name) && name !== 'Import') continue;
		const url = page.url();
		const control = page.locator('button, summary, [role=button]').filter({ hasText: name }).or(page.getByRole('button', { name, exact: true })).nth(nth);
		at(`${where} › ${name} (${tag})`);
		const ok = await control.click({ timeout: 3000 }).then(() => true, () => false);
		if (!ok) continue;
		await page.waitForTimeout(500);
		opened++;
		await audit(page, `${where} › ${name} (${tag})`, `state-${where.replace(/\W+/g, '_')}-${name.replace(/\W+/g, '_').slice(0, 30)}-${tag}`);
		// Each menu's entries that open a sheet in turn (one level down), never a dangerous one.
		const items = await page.getByRole('menuitem').all();
		for (const item of items.slice(0, 6)) {
			const label = ((await item.getAttribute('aria-label')) || (await item.textContent()) || '').trim();
			if (!label || DANGER.test(label) || !(await item.isVisible().catch(() => false))) continue;
			await item.click({ timeout: 3000 }).catch(() => {});
			await page.waitForTimeout(500);
			await audit(page, `${where} › ${name} › ${label} (${tag})`, `state-${where.replace(/\W+/g, '_')}-${label.replace(/\W+/g, '_').slice(0, 30)}-${tag}`);
			await closeAll(page, url);
			await control.click({ timeout: 3000 }).catch(() => {});
			await page.waitForTimeout(300);
		}
		await closeAll(page, url);
	}
	return opened;
}

/** Whatever is open, closed: Escape, and back where it was if it went elsewhere. */
async function closeAll(page, url) {
	for (let i = 0; i < 3; i++) {
		if (!(await page.locator('[role=dialog]:visible, [role=menu]:visible').count().catch(() => 0))) break;
		await page.keyboard.press('Escape');
		await page.waitForTimeout(200);
	}
	if (page.url() !== url) await page.goto(url, { waitUntil: 'load' }).catch(() => {});
}

/** A stand-in phone paired from Settings → Devices, as devices-smoke.mjs pairs one, seen listed, then let go. */
async function pairPhone(page, where, tag) {
	const section = page.locator('section[aria-labelledby="devices-heading"]');
	if (!(await section.count())) return false;
	await section.getByRole('button', { name: 'Connect a phone' }).click({ timeout: 5000 });
	const code = (await section.locator('dd').nth(1).innerText({ timeout: 5000 })).trim();
	await audit(page, `${where} › Connect a phone (${tag})`, `state-devices-code-${tag}`);
	const proxied = { 'x-forwarded-proto': 'https' };
	const paired = await fetch(`${base}/api/device/pair`, { method: 'POST', headers: { ...json, ...proxied }, body: JSON.stringify({ code, name: `Crawl phone ${tag}` }) });
	if (!paired.ok) {
		problem(`${where} (${tag})`, 'pairing', `the code shown did not pair: ${paired.status}`);
		return false;
	}
	const { token } = await paired.json();
	await section.getByText(`Crawl phone ${tag}`).waitFor({ timeout: 10000 }).catch(() => problem(`${where} (${tag})`, 'pairing', 'the paired phone is not listed'));
	await audit(page, `${where} › a phone paired (${tag})`, `state-devices-paired-${tag}`);
	await fetch(`${base}/api/device/self`, { method: 'DELETE', headers: { ...proxied, authorization: `Bearer ${token}` } });
	return true;
}

/** The timeline page's states, one after another: a clip chosen, Transform, the + menu, a title waiting then put in
 *  and edited, its settings, History, Export. */
async function timelineStates(page, tag, at) {
	const where = 'timeline';
	const shot = async (what) => {
		await page.waitForTimeout(500);
		at(`${where} › ${what} (${tag})`);
		await audit(page, `${where} › ${what} (${tag})`, `state-timeline-${what.replace(/\W+/g, '_')}-${tag}`);
	};
	await page.getByRole('group', { name: 'Timeline' }).waitFor({ timeout: 30000 });
	await page.waitForTimeout(1000);
	const block = page.locator('[data-block^="item:"]').first();
	await block.click({ timeout: 5000 }).catch(() => {});
	await shot('a clip chosen');
	if (await page.getByRole('button', { name: 'Transform the clip' }).isEnabled().catch(() => false)) {
		await page.getByRole('button', { name: 'Transform the clip' }).click();
		await shot('Transform');
		await page.getByRole('button', { name: 'Stop transforming the clip' }).click().catch(() => {});
	}
	await page.getByRole('button', { name: 'Import', exact: true }).click();
	await shot('+ menu');
	await page.getByRole('menuitem', { name: 'Text' }).click().catch(() => page.keyboard.press('Escape'));
	const waiting = page.getByRole('region', { name: 'Waiting to go on the timeline' });
	if (await waiting.isVisible({ timeout: 3000 }).catch(() => false)) {
		await shot('a title waiting');
		await page.getByRole('button', { name: /, waiting$/ }).first().click().catch(() => {});
		await page.getByRole('menuitem', { name: 'Put in the storyline' }).click().catch(() => page.keyboard.press('Escape'));
		await page.waitForTimeout(800);
		const title = page.locator('[data-block^="title:"]').first();
		if (await title.count()) {
			await title.click({ timeout: 3000 }).catch(() => {});
			await page.getByRole('button', { name: 'Edit clip' }).click({ timeout: 3000 }).catch(() => {});
			await shot('the title editor');
			await closeAll(page, page.url());
		}
	}
	for (const [name, what] of [
		['Timeline settings', 'settings'],
		['History', 'History']
	]) {
		await page.getByRole('button', { name, exact: true }).click({ timeout: 3000 }).catch(() => {});
		await shot(what);
		await closeAll(page, page.url());
	}
	// Export once, on the desktop: it is ffmpeg's work, and the page's progress is the state wanted.
	if (tag === 'desktop') {
		const exp = page.getByRole('button', { name: 'Export', exact: true });
		if (await exp.isEnabled().catch(() => false)) {
			await exp.click();
			await shot('exporting');
			await page.getByRole('button', { name: /^Exporting/ }).click({ timeout: 3000 }).catch(() => {});
			await shot('Exports');
			await closeAll(page, page.url());
		}
	}
	await openEach(page, where, tag, at, 6);
}

async function crawlStates(viewport, tag) {
	const ctx = await browser.newContext(viewport.viewport ? viewport : { viewport });
	const page = await ctx.newPage();
	page.on('dialog', (d) => d.dismiss().catch(() => {}));
	const at = watch(page, 'states');
	const row = { viewport: tag, opened: 0, ms: Date.now() };
	const visit = async (path) => {
		at(`${path} (${tag})`);
		await page.goto(base + path, { waitUntil: 'load' });
		await page.waitForTimeout(1200);
	};
	try {
		// Home and its zones; the Photos page, down its folders, and Recent.
		await visit('/');
		row.opened += await openEach(page, 'home', tag, at);
		await visit('/photos');
		for (let depth = 0; depth < 3; depth++) {
			const folder = page.locator('main button, main a').filter({ hasText: /📁|^\d{4}$|^\d\d\.|crawl|smoke/ }).first();
			if (!(await folder.isVisible().catch(() => false))) break;
			await folder.click({ timeout: 3000 }).catch(() => {});
			await page.waitForTimeout(800);
			at(`photos › folder ${depth + 1} (${tag})`);
			await audit(page, `photos › folder ${depth + 1} (${tag})`, `state-photos-folder${depth + 1}-${tag}`);
		}
		row.opened += await openEach(page, 'photos', tag, at);
		// Settings, every section and the add-on models; a phone paired.
		await visit('/settings');
		for (const [i, h] of (await page.locator('main h2').all()).entries()) {
			await h.scrollIntoViewIfNeeded().catch(() => {});
			const name = ((await h.textContent()) || `section ${i}`).trim();
			at(`settings › ${name} (${tag})`);
			await audit(page, `settings › ${name} (${tag})`, `state-settings-${name.replace(/\W+/g, '_').slice(0, 30)}-${tag}`);
		}
		row.opened += await openEach(page, 'settings', tag, at);
		if (has('devices')) {
			await visit('/settings');
			row.paired = await pairPhone(page, 'settings › Devices', tag).catch((e) => (problem(`settings › Devices (${tag})`, 'pairing', e.message.split('\n')[0]), false));
		}
		// Videos: the list, Takes (one developed, once), a clip; the timeline; Send footage.
		if (has('video')) {
			await visit('/videos');
			row.opened += await openEach(page, 'videos', tag, at);
			if (tag === 'desktop') {
				const develop = page.getByRole('button', { name: /^Develop/ }).first();
				if (await develop.isEnabled().catch(() => false)) {
					await develop.click();
					await page.waitForTimeout(1500);
					at(`videos › developing a take (${tag})`);
					await audit(page, `videos › developing a take (${tag})`, `state-videos-develop-${tag}`);
				}
			}
			if (places.clip) {
				await visit(`/videos/${places.clip}`);
				row.opened += await openEach(page, 'clip', tag, at);
			}
			if (places.timeline) {
				await visit(`/videos/timelines/${places.timeline}`);
				await timelineStates(page, tag, at).catch((e) => problem(`timeline (${tag})`, 'states', e.message.split('\n')[0]));
			}
			if (caps.push) {
				await visit('/send');
				row.opened += await openEach(page, 'send', tag, at);
			}
		}
		// The glossary, and an entry from it.
		await visit('/help/glossary');
		const term = page.locator('main a[href^="/help/glossary/"]').first();
		if (await term.count()) {
			await term.click();
			await page.waitForTimeout(800);
			at(`glossary › an entry (${tag})`);
			await audit(page, `glossary › an entry (${tag})`, `state-glossary-entry-${tag}`);
		}
		// The ⓘ popovers: in the photo editor, whose sliders each have one.
		if (places.photos[0]) {
			await visit(`/edit/${places.photos[0]}`);
			await page.getByRole('slider').first().waitFor({ state: 'attached', timeout: 60000 }).catch(() => {});
			const infos = page.getByRole('button', { name: /^What is / });
			const n = Math.min(3, await infos.count());
			for (let i = 0; i < n; i++) {
				const info = infos.nth(i);
				if (!(await info.isVisible().catch(() => false))) continue;
				const label = await info.getAttribute('aria-label');
				await info.click({ timeout: 3000 }).catch(() => {});
				await page.waitForTimeout(400);
				at(`editor › ${label} (${tag})`);
				await audit(page, `editor › ${label} (${tag})`, `state-info-${i}-${tag}`);
				await closeAll(page, page.url());
				row.opened++;
			}
		}
	} catch (e) {
		problem(`states (${tag})`, 'states', e.message.split('\n')[0]);
	}
	row.ms = Date.now() - row.ms;
	report.states.push(row);
	await ctx.close();
}
// ------------------------------------------------------------------------------------------------- 5. monkey

/** The server's own process, when the crawl shares its process namespace (`--pid container:…`): found by name. */
const server = { pid: null, samples: [], climbed: false };
function findServer() {
	try {
		for (const pid of readdirSync('/proc').filter((d) => /^\d+$/.test(d))) {
			const comm = readFileSync(`/proc/${pid}/comm`, 'utf8').trim();
			if (comm === 'tonality') return Number(pid);
		}
	} catch {
		/* Not Linux, or not allowed to look. */
	}
	return null;
}
/** Its resident memory now, in bytes; null when it can't be read (or is gone). */
function serverMemory() {
	if (!server.pid) return null;
	try {
		const kb = /VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${server.pid}/status`, 'utf8'))?.[1];
		return kb ? Number(kb) * 1024 : null;
	} catch {
		return null;
	}
}

/** Runs in the page: what the monkey can act on, each marked `data-crawl-i` to be found again; within the dialog or
 *  menu on top when one is open, unless `outside` (a tap beside it). */
function targetsInPage({ danger, heavy, heavyLeft, outside }) {
	const isDanger = new RegExp(danger, 'i');
	const isHeavy = new RegExp(heavy, 'i');
	for (const el of document.querySelectorAll('[data-crawl-i]')) el.removeAttribute('data-crawl-i');
	const visible = (el) => {
		const r = el.getBoundingClientRect();
		const s = getComputedStyle(el);
		return r.width > 0 && r.height > 0 && s.visibility !== 'hidden' && s.display !== 'none' && !el.closest('[aria-hidden=true],[inert]');
	};
	const name = (el) =>
		(el.getAttribute('aria-label') || el.getAttribute('title') || el.textContent || el.getAttribute('placeholder') || (el.id && document.querySelector(`label[for="${el.id}"]`)?.textContent) || el.closest('label')?.textContent || el.getAttribute('data-testid') || '')
			.trim()
			.replace(/\s+/g, ' ')
			.slice(0, 60);
	const layers = [...document.querySelectorAll('[role=dialog], [role=menu]')].filter(visible);
	const scope = layers.length && !outside ? layers.at(-1) : document;
	const sel = 'button, a[href], input:not([type=hidden]):not([type=file]), select, textarea, summary, [contenteditable=true], [role=button], [role=slider], [role=tab], [role=menuitem], [role=menuitemradio], [role=radio], [role=checkbox], [role=switch], [data-bracket], [data-ruler], [role=group][aria-label=Timeline], canvas';
	const out = [];
	const counts = new Map();
	for (const el of scope.querySelectorAll(sel)) {
		if (!visible(el) || el.disabled || el.getAttribute('aria-disabled') === 'true') continue;
		const n = name(el);
		if (isDanger.test(n) || (!heavyLeft && isHeavy.test(n))) continue;
		if (el.tagName === 'A' && (el.target === '_blank' || /^(https?:|mailto:)/.test(el.getAttribute('href')) && !el.href.startsWith(location.origin))) continue;
		if (el.tagName === 'A' && /download|\/file(\?|$)/.test(el.getAttribute('href'))) continue;
		const r = el.getBoundingClientRect();
		const tag = el.tagName.toLowerCase();
		const role = el.getAttribute('role') ?? (el.dataset.bracket !== undefined ? 'bracket' : el.dataset.ruler !== undefined ? 'ruler' : null);
		const key = `${tag}|${role ?? ''}|${n}`;
		const nth = counts.get(key) ?? 0;
		counts.set(key, nth + 1);
		const kind = tag === 'select' ? 'select' : tag === 'textarea' || el.isContentEditable || (tag === 'input' && !['range', 'checkbox', 'radio', 'button', 'submit', 'color'].includes(el.type)) ? 'text' : tag === 'input' && el.type === 'range' ? 'range' : 'control';
		el.setAttribute('data-crawl-i', String(out.length));
		out.push({ i: out.length, tag, role, name: n, nth, kind, heavy: isHeavy.test(n), x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height });
	}
	return out;
}

/** Runs in the page: controls drawn at no size, or where no one can reach them (off the page, or clipped away by a
 *  box that doesn't scroll), and whether the page scrolls sideways. */
function layoutInPage() {
	const bad = [];
	const W = Math.max(document.documentElement.scrollWidth, innerWidth);
	const H = Math.max(document.documentElement.scrollHeight, innerHeight);
	const sel = 'button, a[href], input:not([type=hidden]):not([type=file]), select, textarea, summary, [role=button], [role=slider], [role=tab], [role=menuitem], [role=checkbox], [role=switch]';
	for (const el of document.querySelectorAll(sel)) {
		const s = getComputedStyle(el);
		if (s.display === 'none' || s.visibility === 'hidden' || Number(s.opacity) === 0 || el.closest('[aria-hidden=true],[inert],.sr-only,.hidden')) continue;
		if (!el.getClientRects().length) continue; // not drawn at all (inside something hidden)
		if (el.closest('details:not([open])') && el.tagName !== 'SUMMARY' && !el.closest('details:not([open]) > summary')) continue;
		// A timeline's clips scroll inside it, by its own hand.
		if (el.closest('[role=group][aria-label=Timeline]')) continue;
		const r = el.getBoundingClientRect();
		const label = `${el.tagName.toLowerCase()} “${(el.getAttribute('aria-label') || el.textContent || '').trim().slice(0, 40)}”`;
		if (r.width < 1 || r.height < 1) {
			if (s.position === 'absolute' && (s.clip !== 'auto' || s.clipPath !== 'none')) continue; // visually hidden on purpose
			bad.push(`${label} at zero size (${Math.round(r.width)}×${Math.round(r.height)})`);
			continue;
		}
		// Reached by scrolling a box it sits in: off the page is fine there, so long as the box can scroll to it.
		let scroller = null;
		let fixed = false;
		for (let a = el.parentElement; a && a !== document.body && a !== document.documentElement; a = a.parentElement) {
			const as = getComputedStyle(a);
			// A fixed box (a sheet, a menu) is clipped by nothing it sits in.
			if (as.position === 'fixed') {
				fixed = true;
				break;
			}
			if (/auto|scroll/.test(as.overflowX + as.overflowY) && (a.scrollHeight > a.clientHeight + 1 || a.scrollWidth > a.clientWidth + 1)) {
				scroller = a;
				break;
			}
			const clipsX = /hidden|clip/.test(as.overflowX);
			const clipsY = /hidden|clip/.test(as.overflowY);
			if (!clipsX && !clipsY) continue;
			const ar = a.getBoundingClientRect();
			if ((clipsX && (r.right <= ar.left + 1 || r.left >= ar.right - 1)) || (clipsY && (r.bottom <= ar.top + 1 || r.top >= ar.bottom - 1))) {
				// Help folded to its first lines, a More beside it: what it folds away is meant to wait.
				if (as.webkitLineClamp && as.webkitLineClamp !== 'none') {
					scroller = a;
					break;
				}
				bad.push(`${label} clipped away by its ${a.tagName.toLowerCase()}`);
				scroller = a;
				break;
			}
		}
		if (scroller) continue;
		const [x0, y0] = fixed ? [0, 0] : [scrollX, scrollY];
		const [w, h] = fixed ? [innerWidth, innerHeight] : [W, H];
		if (r.right + x0 <= 0 || r.left + x0 >= w || r.bottom + y0 <= 0 || r.top + y0 >= h) bad.push(`${label} off screen (${Math.round(r.left)}, ${Math.round(r.top)})`);
	}
	return { bad: [...new Set(bad)].slice(0, 6), sideways: document.documentElement.scrollWidth > innerWidth + 1, width: innerWidth };
}

/** What a page keeps on the server, read through the API: a timeline, a photo's edit, a clip's edit. */
function savedOf(url) {
	const path = new URL(url).pathname;
	let m;
	if ((m = /^\/videos\/timelines\/([^/]+)$/.exec(path))) return { kind: 'timeline', url: `/api/video/timelines/${m[1]}`, pick: (j) => j.timeline };
	if ((m = /^\/edit\/([^/]+)$/.exec(path))) return { kind: 'photo', url: `/api/assets/${m[1]}/edit`, pick: (j) => j.edit };
	if ((m = /^\/videos\/([0-9a-f]{40}[^/]*)$/.exec(path))) return { kind: 'clip', url: `/api/video/clips/${m[1]}/edit`, pick: (j) => j };
	return null;
}
async function readSaved(page) {
	const s = savedOf(page.url());
	if (!s) return undefined;
	const r = await fetch(base + s.url).catch(() => null);
	return r?.ok ? s.pick(await r.json()) : null;
}
/** The saved state once it stops changing (a page keeps a change a moment after it is made). */
async function settled(page) {
	// The photo editor keeps a change once it has rested four seconds (a checkpoint); a timeline and a clip at once.
	if (savedOf(page.url())?.kind === 'photo') await page.waitForTimeout(4500);
	let last = await readSaved(page);
	for (let i = 0; i < 20; i++) {
		await page.waitForTimeout(700);
		const saving = await page.getByText('Saving…').isVisible().catch(() => false);
		const now = await readSaved(page);
		if (!saving && monkey.same(now, last)) return now;
		last = now;
	}
	return last;
}
/** Runs in the page: what it shows of its saved state, for a reload to show again. */
function shownInPage() {
	const total = [...document.querySelectorAll('[role=timer]')].map((e) => e.textContent.split('/').pop().trim());
	return {
		h1: document.querySelector('h1')?.textContent.trim() ?? '',
		total,
		items: document.querySelectorAll('[data-block^="item:"]').length,
		titles: document.querySelectorAll('[data-block^="title:"]').length,
		sliders: Object.fromEntries([...document.querySelectorAll('[role=slider][aria-valuenow]:not([data-bracket])')].map((e) => [e.getAttribute('aria-label'), e.getAttribute('aria-valuenow')]))
	};
}

/** One browser page under watch: every breach of an invariant since the last look, and requests still waiting. */
function guard(page, state) {
	const pending = new Map();
	const breach = (kind, detail) => state.breaches.push({ kind, detail: String(detail).slice(0, 500), url: page.url().replace(base, '') });
	page.on('pageerror', (e) => breach('page error', `${e.message}\n${(e.stack ?? '').split('\n').slice(1, 6).join('\n')}`));
	page.on('console', (m) => {
		if (m.type() === 'error' && !/WebGPU unavailable|401 \(Unauthorized\)|the server responded with a status of 4\d\d/.test(m.text()) && !(isErrorPage(new URL(page.url()).pathname) && /Not found/.test(m.text()))) breach('console error', m.text());
	});
	page.on('request', (r) => pending.set(r, Date.now()));
	// A new document: what the last one asked for is let go by the browser, not always with an event to say so.
	page.on('load', () => {
		for (const [r, t] of pending) if (r.frame().url() !== page.url() || Date.now() - t > 5000) pending.delete(r);
	});
	page.on('requestfinished', (r) => pending.delete(r));
	page.on('requestfailed', (r) => pending.delete(r));
	page.on('response', (r) => {
		pending.delete(r.request());
		if (!r.url().startsWith(base)) return;
		const path = r.url().replace(base, '');
		const method = r.request().method();
		if (r.status() >= 500) breach(`HTTP ${r.status()}`, `${method} ${path}`);
		else if (r.status() >= 400 && !monkey.expected4xx(method, path, r.status(), { errorPage: isErrorPage(new URL(page.url()).pathname) })) breach(`HTTP ${r.status()}`, `${method} ${path}`);
	});
	page.on('dialog', (d) => d.dismiss().catch(() => {}));
	page.on('popup', (p) => p.close().catch(() => {}));
	return {
		waiting: () => [...pending.entries()].filter(([, t]) => Date.now() - t > 30000).map(([r]) => `${r.method()} ${r.url().replace(base, '')}`),
		forget: () => pending.clear()
	};
}

/** The invariants after an action; each breach added to `state.breaches`. */
async function inspect(page, state, guards) {
	const breach = (kind, detail) => state.breaches.push({ kind, detail: String(detail).slice(0, 500), url: page.url().replace(base, '') });
	for (const g of guards) for (const w of g.waiting()) breach('request waiting 30 s', w);
	const lay = await page.evaluate(layoutInPage).catch(() => null);
	if (lay) {
		if (lay.sideways && lay.width <= 400) breach('sideways at 390 px', page.url().replace(base, ''));
		for (const b of lay.bad) breach('control out of reach', b);
	}
	const up = await fetch(`${base}/api/health`, { signal: AbortSignal.timeout(10000) }).then((r) => r.ok, () => false);
	if (!up) breach('server down', '/api/health did not answer in 10 s');
	if (server.pid) {
		const rss = serverMemory();
		if (rss === null) breach('server down', `its process (${server.pid}) is gone`);
		else server.samples.push([Date.now(), rss]);
		const climb = !server.climbed && monkey.climbing(server.samples);
		if (climb) {
			server.climbed = true;
			breach('server memory climbing', `${(climb.early / 2 ** 20).toFixed(0)} MB → ${(climb.end / 2 ** 20).toFixed(0)} MB, never coming down`);
		}
	}
}

/** The actions of a timeline: trim, move, cut, remove, undo, a burst of them. */
const TIMELINE_TOOLS = ['Cut the clip at the playhead', 'Remove the clip', 'Undo', 'Redo', 'Separate the clip’s sound', 'Transform the clip'];

/** The next step, drawn from `r` against the page as it is. */
async function plan(page, r, env) {
	const touch = env.touch;
	const saved = !!savedOf(page.url());
	const timeline = saved && savedOf(page.url()).kind === 'timeline';
	const kind = monkey.chooseAction(r, { touch, timeline, saved });
	const step = { action: kind, url: page.url() };
	const targets = async (outside = false) => page.evaluate(targetsInPage, { danger: monkey.DANGER.source, heavy: monkey.HEAVY.source, heavyLeft: env.heavyLeft > 0, outside }).catch(() => []);
	const describe = (t) => (t ? { tag: t.tag, role: t.role, name: t.name, nth: t.nth } : null);
	switch (kind) {
		case 'click':
		case 'longpress':
		case 'drag': {
			const ts = await targets(r.chance(0.08));
			const pool = kind === 'drag' ? ts.filter((t) => ['bracket', 'ruler', 'slider', 'group'].includes(t.role) || t.tag === 'canvas' || t.kind === 'range' || r.chance(0.2)) : ts;
			const t = r.pick(pool.length ? pool : ts);
			if (!t) return { ...step, action: 'goto', path: r.pick(env.pages) };
			if (t.heavy) env.heavyLeft--;
			return { ...step, target: describe(t), dx: Math.round(r.between(-160, 160)), dy: Math.round(r.chance(0.7) ? r.between(-8, 8) : r.between(-200, 200)), touch };
		}
		case 'type': {
			const ts = (await targets()).filter((t) => t.kind === 'text' || t.kind === 'select' || t.kind === 'range');
			if (!ts.length) return { ...step, action: 'key', key: r.pick(monkey.KEYS) };
			const t = r.pick(ts);
			return { ...step, target: describe(t), text: r.pick(monkey.TEXTS), enter: r.chance(0.5), option: r.int(8) };
		}
		case 'key':
			return { ...step, key: r.pick(monkey.KEYS), times: r.chance(0.2) ? 1 + r.int(8) : 1 };
		case 'scroll':
			return { ...step, dy: Math.round(r.between(-1500, 1500)), dx: r.chance(0.2) ? Math.round(r.between(-400, 400)) : 0, x: r.next(), y: r.next() };
		case 'resize':
			return { ...step, size: r.pick([{ width: 390, height: 844 }, { width: 1440, height: 900 }, { width: 2560, height: 1440 }, { width: 700, height: 900 }]) };
		case 'rotate':
			return { ...step };
		case 'back':
		case 'forward':
			return step;
		case 'reload':
			return { ...step, mid: r.chance(0.5) ? describe(r.pick(await targets())) : null };
		case 'goto':
			return { ...step, path: r.pick(env.pages) };
		case 'twotabs': {
			const sub = [];
			for (let i = 0; i < 3; i++) sub.push(r.chance(0.5) ? { action: 'key', key: r.pick(['Control+z', 'ArrowRight', 'Delete', 'Control+Shift+z']) } : { action: 'click', pickIndex: r.next() });
			return { ...step, sub, here: r.next() };
		}
		case 'burst': {
			const n = 4 + r.int(10);
			const sub = [];
			for (let i = 0; i < n; i++) sub.push(burstStep(r));
			return { ...step, sub };
		}
		case 'checkundo': {
			const n = 2 + r.int(6);
			const sub = [];
			for (let i = 0; i < n; i++) sub.push(timeline ? burstStep(r, false) : { action: 'nudge', pickIndex: r.next(), key: r.pick(['ArrowRight', 'ArrowLeft', 'PageUp', 'End']) });
			return { ...step, sub };
		}
		case 'checkreload':
			return step;
	}
	return step;
}
/** One edit of a timeline, as a finger or a mouse makes it: a trim, a move, a cut, a removal, an undo. */
function burstStep(r, undo = true) {
	const what = r.pick(undo ? ['trim', 'trim', 'move', 'move', 'cut', 'remove', 'select', 'scrub', 'undo', 'redo'] : ['trim', 'move', 'cut', 'remove', 'scrub']);
	return { action: what, pickIndex: r.next(), dx: Math.round(r.between(-120, 120)), edge: r.chance(0.5) ? 'start' : 'end' };
}

/** A pointer gesture: a mouse's, or a finger's through the browser's own touch events. */
async function gesture(page, env, x, y, dx, dy, hold) {
	if (env.touch) {
		const cdp = env.cdp;
		await cdp.send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
		if (hold) await page.waitForTimeout(hold);
		const steps = dx || dy ? 8 : 0;
		for (let i = 1; i <= steps; i++) {
			await cdp.send('Input.dispatchTouchEvent', { type: 'touchMove', touchPoints: [{ x: x + (dx * i) / steps, y: y + (dy * i) / steps }] });
			await page.waitForTimeout(16);
		}
		await cdp.send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
	} else {
		await page.mouse.move(x, y);
		await page.mouse.down();
		if (hold) await page.waitForTimeout(hold);
		if (dx || dy) await page.mouse.move(x + dx, y + dy, { steps: 8 });
		await page.mouse.up();
	}
}

/** The step's target found again on the page, scrolled into view; its centre, or null. */
async function locate(page, env, want) {
	if (!want) return null;
	const ts = await page.evaluate(targetsInPage, { danger: monkey.DANGER.source, heavy: monkey.HEAVY.source, heavyLeft: true, outside: true }).catch(() => []);
	const t = monkey.findTarget(ts, want);
	if (!t) return null;
	const loc = page.locator(`[data-crawl-i="${t.i}"]`);
	await loc.scrollIntoViewIfNeeded({ timeout: 2000 }).catch(() => {});
	const box = await loc.boundingBox().catch(() => null);
	return box ? { loc, x: box.x + box.width / 2, y: box.y + box.height / 2, t } : null;
}

/** A timeline's own pieces, by the share `f` (0–1) of how many there are. */
async function nthOf(page, selector, f) {
	const all = page.locator(selector);
	const n = await all.count();
	if (!n) return null;
	const el = all.nth(Math.min(n - 1, Math.floor(f * n)));
	await el.scrollIntoViewIfNeeded({ timeout: 1500 }).catch(() => {});
	const box = await el.boundingBox().catch(() => null);
	return box ? { el, x: box.x + box.width / 2, y: box.y + box.height / 2 } : null;
}
/** A tool pressed: 'pressed', 'disabled' (there, not enabled), or 'blocked' (something over it, or not there). */
async function pressTool(page, name) {
	const b = page.getByRole('button', { name, exact: true });
	if (!(await b.count().catch(() => 0))) return 'blocked';
	if (!(await b.isEnabled({ timeout: 500 }).catch(() => false))) return 'disabled';
	return b.click({ timeout: 2000 }).then(() => 'pressed', () => 'blocked');
}

/** The step done. Whatever a control does wrong is the invariants' to see; a step that can't be done is skipped. */
async function perform(page, step, env) {
	const T = { timeout: 3000 };
	switch (step.action) {
		case 'click': {
			const at = await locate(page, env, step.target);
			if (!at) return 'gone';
			if (env.touch) await at.loc.tap(T).catch(() => gesture(page, env, at.x, at.y, 0, 0, 0));
			else await at.loc.click(T).catch(() => page.mouse.click(at.x, at.y));
			return;
		}
		case 'longpress': {
			const at = await locate(page, env, step.target);
			if (!at) return 'gone';
			await gesture(page, env, at.x, at.y, 0, 0, 700);
			return;
		}
		case 'drag': {
			const at = await locate(page, env, step.target);
			if (!at) return 'gone';
			await gesture(page, env, at.x, at.y, step.dx, step.dy, 0);
			return;
		}
		case 'type': {
			const at = await locate(page, env, step.target);
			if (!at) return 'gone';
			if (at.t.kind === 'select') {
				const options = await at.loc.locator('option').all();
				if (options.length) await at.loc.selectOption({ index: step.option % options.length }, T).catch(() => {});
			} else if (at.t.kind === 'range') {
				await at.loc.focus().catch(() => {});
				await page.keyboard.press(step.option % 2 ? 'ArrowRight' : 'End');
			} else {
				await at.loc.fill(step.text, T).catch(() => at.loc.click(T).then(() => page.keyboard.insertText(step.text)).catch(() => {}));
				if (step.enter) await page.keyboard.press('Enter');
			}
			return;
		}
		case 'key':
			for (let i = 0; i < (step.times ?? 1); i++) await page.keyboard.press(step.key);
			return;
		case 'scroll': {
			const v = page.viewportSize();
			await page.mouse.move(v.width * step.x, v.height * step.y);
			await page.mouse.wheel(step.dx, step.dy);
			return;
		}
		case 'resize':
			await page.setViewportSize(step.size);
			return;
		case 'rotate': {
			const v = page.viewportSize();
			await page.setViewportSize({ width: v.height, height: v.width });
			return;
		}
		case 'back':
			await page.goBack({ waitUntil: 'load', timeout: 15000 }).catch(() => {});
			return;
		case 'forward':
			await page.goForward({ waitUntil: 'load', timeout: 15000 }).catch(() => {});
			return;
		case 'reload': {
			// Mid-action: the click sent, the reload not waiting for what it does.
			if (step.mid) {
				const at = await locate(page, env, step.mid);
				if (at) at.loc.click({ timeout: 1000, noWaitAfter: true }).catch(() => {});
				await page.waitForTimeout(60);
			}
			await page.reload({ waitUntil: 'load', timeout: 20000 }).catch(() => {});
			return;
		}
		case 'goto':
			await page.goto(base + step.path, { waitUntil: 'load', timeout: 30000 }).catch(() => {});
			return;
		case 'twotabs': {
			// A second tab on the same page; each changes something, then the first is looked at again.
			const other = await page.context().newPage();
			const g = guard(other, env.state);
			env.guards.push(g);
			await other.goto(page.url(), { waitUntil: 'load', timeout: 30000 }).catch(() => {});
			await other.waitForTimeout(1500);
			for (const [i, s] of step.sub.entries()) {
				const tab = i % 2 ? page : other;
				if (s.action === 'key') await tab.keyboard.press(s.key);
				else {
					const ts = await tab.evaluate(targetsInPage, { danger: monkey.DANGER.source, heavy: monkey.HEAVY.source, heavyLeft: false, outside: false }).catch(() => []);
					const t = ts[Math.floor(s.pickIndex * ts.length)];
					if (t) await tab.locator(`[data-crawl-i="${t.i}"]`).click({ timeout: 2000 }).catch(() => {});
				}
				await tab.waitForTimeout(400);
			}
			await other.waitForTimeout(1500);
			await inspect(other, env.state, [g]);
			await other.close();
			env.guards.splice(env.guards.indexOf(g), 1);
			return;
		}
		case 'burst':
			for (const s of step.sub) await perform(page, s, env);
			return;
		case 'trim': {
			const h = await nthOf(page, `[data-bracket="${step.edge}"]`, step.pickIndex);
			if (!h) {
				const b = await nthOf(page, '[data-block^="item:"]', step.pickIndex);
				if (b) await gesture(page, env, b.x, b.y, 0, 0, 0);
				return;
			}
			await gesture(page, env, h.x, h.y, step.dx, 0, 0);
			return;
		}
		case 'move': {
			const b = await nthOf(page, '[data-block]', step.pickIndex);
			if (b) await gesture(page, env, b.x, b.y, step.dx * 2, 0, env.touch ? 450 : 0);
			return;
		}
		case 'select': {
			const b = await nthOf(page, '[data-block]', step.pickIndex);
			if (b) await gesture(page, env, b.x, b.y, 0, 0, 0);
			return;
		}
		case 'scrub': {
			const ruler = await nthOf(page, '[data-ruler]', 0);
			if (ruler) await gesture(page, env, ruler.x + step.dx, ruler.y, 0, 0, 0);
			return;
		}
		case 'cut':
			await pressTool(page, 'Cut the clip at the playhead');
			return;
		case 'remove': {
			const b = await nthOf(page, '[data-block^="item:"]', step.pickIndex);
			if (b) await gesture(page, env, b.x, b.y, 0, 0, 0);
			await pressTool(page, 'Remove the clip');
			return;
		}
		case 'undo':
			await pressTool(page, 'Undo');
			return;
		case 'redo':
			await pressTool(page, 'Redo');
			return;
		case 'nudge': {
			const sliders = page.locator('[role=slider]:visible, input[type=range]:visible');
			const n = await sliders.count();
			if (!n) return;
			await sliders.nth(Math.floor(step.pickIndex * n)).focus().catch(() => {});
			await page.keyboard.press(step.key);
			return;
		}
		case 'checkundo':
			return checkUndo(page, step, env);
		case 'checkreload':
			return checkReload(page, env);
	}
}

/** Undo after N actions gets back to where it began, and Redo forward to where it ended. */
async function checkUndo(page, step, env) {
	const breach = (kind, detail) => env.state.breaches.push({ kind, detail, url: page.url().replace(base, '') });
	const where = savedOf(page.url());
	if (!where) return;
	// From the page itself: a sheet or menu left open over it is closed first, as a person would.
	await closeAll(page, page.url());
	await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
	const start = await settled(page);
	if (start == null) return;
	for (const s of step.sub) {
		await perform(page, s, env);
		await settled(page);
	}
	const end = await settled(page);
	if (monkey.same(start, end)) return;
	const undo = async () => {
		await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
		if (where.kind === 'timeline') return pressTool(page, 'Undo');
		await page.keyboard.press('Control+z');
		return 'pressed';
	};
	const redo = async () => {
		await page.evaluate(() => document.activeElement instanceof HTMLElement && document.activeElement.blur());
		if (where.kind === 'timeline') await pressTool(page, 'Redo');
		else await page.keyboard.press('Control+Shift+z');
	};
	let presses = 0;
	let now = end;
	let last = 'pressed';
	while (!monkey.same(now, start) && presses < step.sub.length * 3 + 3) {
		last = await undo();
		// Something over the page (an action opened a sheet): Undo can't be reached, so nothing is shown either way.
		if (last === 'blocked') {
			await closeAll(page, page.url());
			last = await undo();
			if (last === 'blocked') return;
		}
		if (last === 'disabled') break;
		presses++;
		now = await settled(page);
	}
	if (!monkey.same(now, start)) {
		breach('undo did not go back', `${where.kind}: ${step.sub.length} actions, ${presses} undos${last === 'disabled' ? ', then Undo turned off' : ''}, still ${diff(start, now)}`);
		return;
	}
	for (let i = 0; i < presses; i++) await redo();
	now = await settled(page);
	if (!monkey.same(now, end)) breach('redo did not go forward', `${where.kind}: ${presses} redos after ${presses} undos: ${diff(end, now)}`);
}
/** Where two saved states first part, in a line. */
function diff(a, b, path = '') {
	a = monkey.normalise(a);
	b = monkey.normalise(b);
	if (JSON.stringify(a) === JSON.stringify(b)) return 'the same';
	if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return `${path || 'it'}: ${JSON.stringify(a)?.slice(0, 80)} → ${JSON.stringify(b)?.slice(0, 80)}`;
	for (const k of new Set([...Object.keys(a), ...Object.keys(b)])) if (JSON.stringify(a[k]) !== JSON.stringify(b[k])) return diff(a[k], b[k], `${path}/${k}`);
	return 'the same';
}

/** A reload shows the same saved state, and doesn't change it. */
async function checkReload(page, env) {
	const breach = (kind, detail) => env.state.breaches.push({ kind, detail, url: page.url().replace(base, '') });
	const where = savedOf(page.url());
	if (!where) return;
	const before = await settled(page);
	const shown = await page.evaluate(shownInPage).catch(() => null);
	await page.reload({ waitUntil: 'load', timeout: 30000 }).catch(() => {});
	await page.waitForTimeout(3000);
	const after = await settled(page);
	const again = await page.evaluate(shownInPage).catch(() => null);
	if (!monkey.same(before, after)) breach('reload changed the saved state', `${where.kind}: ${diff(before, after)}`);
	// The sliders a reload shows are those of the tool it opens on: those shown both times are compared.
	if (shown && again) for (const k of Object.keys(shown.sliders)) if (!(k in again.sliders)) delete shown.sliders[k];
	if (again) for (const k of Object.keys(again.sliders)) if (shown && !(k in shown.sliders)) delete again.sliders[k];
	if (shown && again && JSON.stringify(shown) !== JSON.stringify(again)) breach('reload shows something else', `${where.kind}: ${diff(shown, again)}`);
}

/** One episode: a fresh device and page, `EPISODE` actions, the invariants after each. */
async function episode(seedOf, n, env0, steps0 = null) {
	const r = monkey.rng(seedOf * 1009 + n);
	const device = steps0 ? steps0.device : r.pick(Object.keys(DEVICES));
	const ctx = await browser.newContext({ ...DEVICES[device] });
	const page = await ctx.newPage();
	const state = { breaches: [] };
	const env = { ...env0, touch: !!DEVICES[device].hasTouch, cdp: await ctx.newCDPSession(page), state, guards: [], heavyLeft: env0.heavyLeft };
	env.guards.push(guard(page, state));
	const steps = [];
	const found = [];
	const start = steps0 ? steps0.start : r.pick(env.pages);
	await page.goto(base + start, { waitUntil: 'load', timeout: 30000 }).catch(() => {});
	await page.waitForTimeout(1500);
	const total = steps0 ? steps0.steps.length : EPISODE;
	for (let i = 0; i < total && (steps0 || Date.now() < env.until); i++) {
		const step = steps0 ? steps0.steps[i] : await plan(page, r, env);
		steps.push({ ...step, n: i, url: page.url() });
		const t0 = Date.now();
		const said = await Promise.race([perform(page, step, env).catch((e) => `failed: ${e.message.split('\n')[0]}`), new Promise((res) => setTimeout(() => res('timed out'), 120000))]);
		const k = `${step.action}${said ? ` (${String(said).slice(0, 30)})` : ''}`;
		env0.kinds[k] = (env0.kinds[k] ?? 0) + 1;
		if (VERBOSE) console.error(`  ${device} ${page.url().replace(base, '')} ${step.action} ${step.target ? `“${step.target.name}”` : step.key ?? step.path ?? ''} ${said ?? ''}`);
		if (said === 'timed out') state.breaches.push({ kind: 'action stuck', detail: `${step.action} took over 2 min`, url: page.url().replace(base, '') });
		await page.waitForTimeout(250);
		await inspect(page, state, env.guards);
		env0.actions++;
		env.ms.push(Date.now() - t0);
		while (state.breaches.length) {
			const b = state.breaches.shift();
			found.push({ ...b, step: i });
			const key = monkey.breachKey(b);
			const known = env.breaches.get(key);
			if (known) known.count++;
			else {
				const file = `failures/${String(env.breaches.size + 1).padStart(3, '0')}-seed${seedOf}-ep${n}.json`;
				if (!steps0) writeFileSync(`${out}/${file}`, JSON.stringify({ ...monkey.failure({ seed: seedOf, device, breach: b, steps, base }), start, episode: n }, null, 2));
				env.breaches.set(key, { ...b, key, count: 1, seed: seedOf, episode: n, device, step: i, file: steps0 ? null : file });
				console.error(`  breach: ${key} (seed ${seedOf}, episode ${n}, step ${i}, ${device})`);
			}
		}
		// A page that went somewhere else (a link off the app, a download) is brought back.
		if (!page.url().startsWith(base)) await page.goto(base + start, { waitUntil: 'load' }).catch(() => {});
	}
	await ctx.close();
	env0.heavyLeft = env.heavyLeft;
	return found;
}

async function runMonkey() {
	mkdirSync(`${out}/failures`, { recursive: true });
	server.pid = findServer();
	const pages = [...places.pages, ...places.photos.map((k) => `/edit/${k}`), ...ERROR_PAGES.slice(0, 2)];
	// The timeline's page drawn more often: it has the most to break.
	if (places.timeline) pages.push(`/videos/timelines/${places.timeline}`, `/videos/timelines/${places.timeline}`, `/videos/timelines/${places.timeline}`);
	const env = { pages, actions: 0, ms: [], breaches: new Map(), heavyLeft: 0, until: 0, kinds: {} };
	const result = { seconds: MONKEY, seeds: [], serverPid: server.pid };
	const t0 = Date.now();
	for (const { seed: s, seconds } of monkey.share(MONKEY, SEEDS)) {
		const row = { seed: s, episodes: 0, actions: env.actions, breaches: 0, started: Date.now() };
		env.until = Date.now() + seconds * 1000;
		env.heavyLeft = 3;
		console.error(`monkey: seed ${s} for ${seconds} s…`);
		for (let n = 0; Date.now() < env.until; n++) {
			row.breaches += (await episode(s, n, env).catch((e) => (problem(`monkey seed ${s} episode ${n}`, 'monkey', e.message.split('\n')[0]), []))).length;
			row.episodes++;
		}
		row.actions = env.actions - row.actions;
		row.ms = Date.now() - row.started;
		result.seeds.push(row);
	}
	const ms = env.ms.sort((a, b) => a - b);
	Object.assign(result, {
		ms: Date.now() - t0,
		actions: env.actions,
		actionMs: { p50: ms[Math.floor(ms.length / 2)] ?? 0, p95: ms[Math.floor(ms.length * 0.95)] ?? 0, max: ms.at(-1) ?? 0 },
		memory: server.samples.length ? { first: server.samples[0][1], last: server.samples.at(-1)[1], max: Math.max(...server.samples.map((s) => s[1])) } : null,
		kinds: env.kinds,
		breaches: [...env.breaches.values()]
	});
	return result;
}

/** A failure file played again, step by step, on the device it broke on: whether the breach comes back. */
async function replay(file) {
	const f = monkey.readFailure(readFileSync(file, 'utf8'));
	server.pid = findServer();
	const env = { pages: [], actions: 0, ms: [], breaches: new Map(), heavyLeft: 99, until: Infinity, kinds: {} };
	console.error(`replaying ${file}: ${f.steps.length} steps on a ${f.device}, looking for “${monkey.breachKey(f.breach)}”`);
	const found = await episode(f.seed, f.episode ?? 0, env, { device: f.device, start: f.start, steps: f.steps });
	const again = found.filter((b) => monkey.breachKey(b) === monkey.breachKey(f.breach));
	const result = { file, breach: f.breach, again: again.length > 0, others: found.filter((b) => monkey.breachKey(b) !== monkey.breachKey(f.breach)).map(monkey.breachKey) };
	console.log(result.again ? `STILL BREAKS: ${monkey.breachKey(f.breach)} (step ${again[0].step})` : `fixed: ${monkey.breachKey(f.breach)} did not happen again`);
	for (const o of new Set(result.others)) console.log(`  also: ${o}`);
	return result;
}
// ---------------------------------------------------------------------------------------------------- run

let replayed = null;
try {
	const ctx = await browser.newContext();
	await discover(ctx.request);
	const photos = await findPhotos(ctx.request).catch((e) => (problem('photos', 'listing', e.message), []));
	report.photos = photos.map((f) => `${f.rootName}/${f.path}`);
	// Two photos open for the states and the monkey: the editor is a page like any other.
	for (const f of photos.slice(0, 2)) {
		const r = await ctx.request.post(`${base}/api/folders/${f.root}/open`, { data: { path: f.path } });
		if (r.ok()) places.photos.push((await r.json()).key);
	}
	await ctx.close();
	if (REPLAY) replayed = await replay(REPLAY);
	else {
		const stage = async (name, f) => {
			if (!STAGES.has(name)) return;
			const t0 = Date.now();
			await f();
			(report.timings ??= {})[name] = Math.round((Date.now() - t0) / 1000);
		};
		await stage('pages', async () => {
			for (const [tag, d] of Object.entries(DEVICES)) {
				console.error(`pages, ${tag}…`);
				await crawlPages(d, tag);
			}
		});
		await stage('states', async () => {
			for (const [tag, d] of Object.entries(DEVICES)) {
				console.error(`states, ${tag}…`);
				await crawlStates(d, tag);
			}
		});
		await stage('editor', async () => {
			console.error(`${photos.length} photos; the editor, on a desktop…`);
			await editorRound(WIDE, 'desktop', photos);
			console.error('the editor, on a phone…');
			await editorRound(PHONE, 'phone', photos.slice(0, 3));
			console.error('the editor, on a phone on its side…');
			await editorRound(LANDSCAPE, 'landscape', photos.slice(0, 2));
		});
		await stage('load', async () => {
			if (SECONDS > 0 && photos.length) {
				console.error(`load: ${WORKERS} browsers for ${SECONDS} s…`);
				report.load = await load(photos);
			}
		});
		await stage('monkey', async () => {
			if (MONKEY > 0) report.monkey = await runMonkey();
		});
	}
} finally {
	await browser.close();
	report.finished = new Date().toISOString();
	if (replayed) report.replay = replayed;
	writeFileSync(`${out}/report.json`, JSON.stringify(report, null, 2));
	writeFileSync(`${out}/report.md`, summary(report));
	console.log(summary(report));
}
// A replay exits non-zero while the failure still happens.
if (replayed?.again) process.exitCode = 1;

function summary(r) {
	const lines = [`# Crawl of ${r.base}`, '', `${r.started} → ${r.finished}`, ''];
	const kinds = {};
	for (const p of r.problems) (kinds[p.kind] ??= []).push(p);
	lines.push(`## Problems: ${r.problems.length}`, '');
	for (const [k, ps] of Object.entries(kinds)) {
		lines.push(`- **${k}** ×${ps.length}`);
		for (const d of [...new Set(ps.map((p) => `${p.detail} — ${p.where}`))].slice(0, 6)) lines.push(`  - ${d}`);
	}
	if (r.replay) {
		lines.push('', `## Replay of ${r.replay.file}`, '', r.replay.again ? `**Still breaks:** ${r.replay.breach.kind}: ${r.replay.breach.detail}` : `Fixed: ${r.replay.breach.kind} did not happen again.`);
		for (const o of new Set(r.replay.others)) lines.push(`- also: ${o}`);
	}
	if (r.monkey) {
		const m = r.monkey;
		const mb = (b) => (b / 2 ** 20).toFixed(0);
		lines.push('', `## Monkey: ${m.actions} actions in ${Math.round(m.ms / 1000)} s over seeds ${m.seeds.map((s) => s.seed).join(', ')}; ${m.breaches.length} distinct breaches`, '');
		lines.push(`Per action: p50 ${m.actionMs.p50} ms, p95 ${m.actionMs.p95} ms, max ${m.actionMs.max} ms. Server memory: ${m.memory ? `${mb(m.memory.first)} MB at the start, ${mb(m.memory.max)} MB at most, ${mb(m.memory.last)} MB at the end` : 'not watched (run with --pid container:<server>)'}.`, '');
		lines.push(`Actions: ${Object.entries(m.kinds ?? {}).sort((a, b) => b[1] - a[1]).map(([k, v]) => `${k} ${v}`).join(', ')}.`, '');
		lines.push('| Seed | Episodes | Actions | Breaches | s |', '|---|---|---|---|---|');
		for (const s of m.seeds) lines.push(`| ${s.seed} | ${s.episodes} | ${s.actions} | ${s.breaches} | ${Math.round(s.ms / 1000)} |`);
		lines.push('', '| Breach | Times | First seen | Replay |', '|---|---|---|---|');
		for (const b of m.breaches) lines.push(`| ${b.key.replace(/\|/g, '\\|')} | ${b.count} | seed ${b.seed}, episode ${b.episode}, step ${b.step}, ${b.device}, ${b.url} | \`${b.file}\` |`);
	}
	if (r.states?.length) {
		lines.push('', '## States', '', '| Device | Opened | Phone paired | s |', '|---|---|---|---|');
		for (const s of r.states) lines.push(`| ${s.viewport} | ${s.opened} | ${s.paired ?? ''} | ${Math.round(s.ms / 1000)} |`);
	}
	if (r.timings) lines.push('', `Stages, in seconds: ${Object.entries(r.timings).map(([k, v]) => `${k} ${v}`).join(', ')}.`);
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
