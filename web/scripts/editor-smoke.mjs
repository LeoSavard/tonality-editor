// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Drives every editor section against a running server and prints the edit it saved, so a refactor of the
// editor can be checked by running this before and after and comparing the output.
//
//   node scripts/editor-smoke.mjs <base-url> <photo path on the server> [--narrow] [--fallback]
//
// --narrow uses a phone-sized viewport (the tab bar) instead of the desktop accordion; --fallback leaves
// WebGPU off, as in a browser without it. Run from web/ inside the dev container with --network host, against
// `./dev/serve`. The photo's edit is reset to the original first.
import { chromium } from 'playwright';
import { GROUPS, TOOLS } from '../src/lib/editor/catalog.ts';

const [base, photo] = process.argv.slice(2).filter((a) => !a.startsWith('--'));
const narrow = process.argv.includes('--narrow');
const fallback = process.argv.includes('--fallback');
if (!base || !photo) throw new Error('usage: editor-smoke.mjs <base-url> <photo path> [--narrow] [--fallback]');

const gpuArgs = fallback ? [] : ['--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'];
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', ...gpuArgs] });
const log = (...a) => console.error(...a);
/** The first visible match — controls exist twice at some widths (tab bar and accordion). Waits up to 5 s: a
 *  section's content can render a moment after it opens. */
const visible = async (locator) => {
	for (let t = 0; t < 50; t++) {
		for (const l of await locator.all()) if (await l.isVisible()) return l;
		await new Promise((r) => setTimeout(r, 100));
	}
	return null;
};

try {
	const page = await browser.newPage({ viewport: narrow ? { width: 390, height: 844 } : { width: 1400, height: 1000 }, deviceScaleFactor: 1 });
	// Every "More" fold open (`$lib/ui/kit/More.svelte`, remembered per device), so folded controls can be reached.
	await page.addInitScript(() => { for (const k of ['film', 'lens']) localStorage.setItem(`tonality.more.${k}`, '1'); });
	page.on('pageerror', (e) => log('[pageerror]', e.message));
	page.on('console', (m) => ['error', 'warning'].includes(m.type()) && !m.text().includes('WebGPU unavailable') && log(`[console ${m.type()}]`, m.text()));

	const open = async () => {
		await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
		await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
		return page.url().split('/edit/')[1];
	};
	const key = await open();
	const state = async () => (await page.request.get(`${base}/api/assets/${key}/edit`)).json();
	await page.request.post(`${base}/api/assets/${key}/history/checkout`, { data: { node: 'original' } });
	await open();
	const mode = (await page.getByText('No WebGPU here').count()) ? 'fallback' : 'webgpu';
	log('mode:', mode);
	if (mode === 'webgpu' && fallback) throw new Error('expected the fallback');
	if (mode === 'fallback' && !fallback) throw new Error('no WebGPU adapter: run on the GPU host, or pass --fallback');

	// The keys zoom: + a step in (the readout says how far), 0 back to fit (the readout goes). On a desktop: the phone's
	// layout has no readout, nor a keyboard.
	await page.waitForFunction(() => document.documentElement.dataset.picture === 'shown', null, { timeout: 120000 });
	if (!narrow) {
		const readout = page.getByRole('button', { name: /^Fit · \d+ %$/ });
		await page.keyboard.press('+');
		await readout.first().waitFor({ timeout: 5000 });
		log('+ zooms in:', await readout.first().textContent());
		await page.keyboard.press('0');
		await readout.first().waitFor({ state: 'detached', timeout: 5000 });
		log('0 goes back to fit');
	}

	/**
	 * The tool named `label` and its group, from the editor's own catalogue (`$lib/editor/catalog.ts`): a renamed
	 * tool fails here, by name, instead of waiting out a timeout on a tab that never comes.
	 */
	const toolOf = (label) => {
		const t = TOOLS.find((x) => x.label === label);
		if (!t) throw new Error(`no tool "${label}" in the catalogue — has it been renamed?`);
		return { tool: t, group: GROUPS.find((g) => g.tools.includes(t.id)) };
	};
	async function section(label) {
		const { tool, group } = toolOf(label);
		// Black and white is named for film too where the film module is built in.
		if (!narrow && tool.id === 'mono' && (await page.locator('summary').filter({ hasText: /^Black & white and film$/ }).count())) label = 'Black & white and film';
		if (narrow) {
			// The group in the tool strip (unless it is open already: tapping the open one puts the tools away), then
			// — in a group of several — the tool's tab.
			const strip = page.locator('nav[aria-label="Tools"]').getByRole('button', { name: group.label, exact: true });
			if ((await strip.getAttribute('aria-pressed')) !== 'true') await strip.click();
			// A group reopens on the tool last chosen in it: the curve, last in Light, fills the sheet, and its corner's
			// Back brings the tabs. A group this server offers one tool of has no tabs (Effects without the depth model).
			const tab = page.getByRole('tab', tool.id === 'mono' ? { name: /^(Black and white|B&W and film)$/ } : { name: tool.short, exact: true });
			if (group.tools.length < 2) return;
			const curveBack = page.locator('section').getByRole('button', { name: 'Back', exact: true });
			if (await curveBack.count()) {
				if (tool.id === 'curve') return;
				await curveBack.click();
			}
			if (await tab.waitFor({ timeout: 2000 }).then(() => true, () => false)) await tab.click();
			return;
		}
		// The section's own header (a group can share its name, as Light does), opened with the group around it.
		const summary = page.locator('summary').filter({ hasText: new RegExp(`^${label}$`) }).last();
		if (!(await summary.count())) throw new Error(`no section ${label}`);
		await summary.evaluate((s) => {
			for (let d = s.parentElement; d; d = d.parentElement?.closest('details') ?? null) if (!d.open) d.open = true;
		});
		await summary.scrollIntoViewIfNeeded();
	}
	async function set(id, value) {
		const button = await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::button'));
		if (!button) throw new Error(`no slider ${id}`);
		await button.click();
		const input = await visible(page.locator(`#${id}-label`).locator('xpath=following-sibling::input'));
		await input.fill(String(value));
		await input.press('Enter');
	}
	async function click(name) {
		const b = await visible(page.getByRole('button', { name, exact: true }));
		if (!b) throw new Error(`no button ${name}`);
		await b.click();
	}

	const steps = [];
	const step = async (name, run) => {
		try {
			await run();
		} catch (e) {
			// Which step failed, not only what timed out.
			e.message = `${name}: ${e.message}`;
			throw e;
		}
		steps.push(name);
	};

	if (!narrow)
		await step('the panel', async () => {
			// Its header no wider than the panel, whatever the camera line (docs/UX-REVIEW-2.md, A1), and a fold
			// opened low in it scrolled into view, its title kept on screen (A6).
			const aside = page.locator('aside[aria-label="Editing tools"]');
			if (!(await aside.evaluate((a) => a.querySelector('header').scrollWidth <= a.clientWidth + 1))) throw new Error('the panel header is wider than the panel');
			const title = aside.locator('#group-history > summary, #section-history > summary').first();
			await title.click();
			await page.waitForTimeout(1200);
			const shown = await aside.evaluate((a) => {
				const s = a.querySelector('div.overflow-y-auto').getBoundingClientRect();
				const d = a.querySelector('#group-history, #section-history').getBoundingClientRect();
				return d.top >= s.top - 1 && (d.bottom <= s.bottom + 1 || d.top <= s.top + 1);
			});
			await title.click();
			if (!shown) throw new Error('History, opened low in the panel, was left below its edge');
		});

	await step('white balance', async () => {
		await section('White balance');
		if (mode === 'webgpu') {
			// The eyedropper: a tap in the middle of the photo sets a custom white balance (logged, then
			// overwritten below, so the saved edit doesn't depend on the photo).
			await click('Pick a neutral');
			const box = await page.locator('canvas').first().boundingBox();
			// A tap before the preview has reached the GPU is ignored and the eyedropper stays armed: tap again.
			const custom = () => page.waitForFunction(() => [...document.querySelectorAll('span')].some((s) => s.textContent === 'Custom'), null, { timeout: 2000 }).then(() => true, () => false);
			for (let i = 0; ; i++) {
				await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
				if (await custom()) break;
				if (i === 5) {
					// Say what the page said, and what was under the tap. The failure this replaces was silent for
					// a while: the autofocus marker is a button over the middle of the frame and it swallowed every
					// click, so the picker stayed armed and the retries all landed on the same blocked spot.
					const [x, y] = [box.x + box.width / 2, box.y + box.height / 2];
					const hit = await page.evaluate(([x, y]) => {
						const el = document.elementFromPoint(x, y);
						return el ? `${el.tagName.toLowerCase()}${el.getAttribute('aria-label') ? ` "${el.getAttribute('aria-label')}"` : ''}` : 'nothing';
					}, [x, y]);
					const said = (await page.locator('[role="status"], p.text-fg-2').allTextContents()).find((s) => /spot/i.test(s));
					throw new Error(`the eyedropper never set a white balance (tap at ${Math.round(x)},${Math.round(y)} hit ${hit}${said ? `; the page said "${said}"` : ''})`);
				}
			}
			const temp = await (await visible(page.getByRole('slider', { name: 'Temperature' }))).getAttribute('aria-valuenow');
			log('eyedropper:', temp, 'K');
		}
		await set('wb-temp', 4800);
		await set('wb-tint', 8);
	});
	await step('light', async () => {
		await section('Light');
		await set('exposure', 0.5);
		await set('contrast', 20);
		await set('highlights', -30);
		await set('shadows', 25);
		await set('whites', 10);
		await set('blacks', -5);
	});
	await step('black and white', async () => {
		await section('Black and white');
		await (await visible(page.getByRole('button', { name: /^Medium/ }))).click();
		await (await visible(page.getByRole('radiogroup', { name: 'Medium' }).getByRole('radio', { name: 'Black & white' }))).click();
		await (await visible(page.getByRole('radio', { name: /^Orthochromatic/ }))).click();
		await (await visible(page.getByRole('radio', { name: 'Red', exact: true }))).click();
		await (await visible(page.getByRole('radio', { name: 'Tungsten' }))).click();
		await set('grain-amount', 30);
		await set('grain-size', 40);
	});
	await step('curve', async () => {
		await section('Curve');
		const s = await visible(page.locator('svg[aria-label^="Tone curve"]'));
		await s.scrollIntoViewIfNeeded();
		const before = await s.getAttribute('aria-label');
		// Relative to the element, so a layout shift between measuring and clicking can't move the point.
		const b = await s.boundingBox();
		await s.click({ position: { x: 0.4 * b.width, y: 0.5 * b.height } });
		await page.waitForFunction((was) => document.querySelector('svg[aria-label^="Tone curve"]')?.getAttribute('aria-label') !== was, before, { timeout: 5000 });
	});
	await step('color', async () => {
		await section('Mixer');
		await set('saturation', 15);
		await (await visible(page.getByRole('radio', { name: 'Blue', exact: true }))).click();
		await set('mix-sat', -40);
	});
	await step('detail', async () => {
		await section('Sharpening and noise');
		await set('sharpen', 20);
		await set('denoise-luma', 10);
	});
	await step('a group opens on its tool', async () => {
		if (narrow) {
			// The phone's strip reopens a group on the tool last chosen in it (Mixer, chosen above): one tap.
			await page.locator('nav[aria-label="Tools"]').getByRole('button', { name: 'Colour', exact: true }).click();
			const on = await page.locator('[role=tab][aria-selected=true]').first().textContent();
			if (on?.trim() !== 'Mixer') throw new Error(`Colour reopened on ${on}, not Mixer`);
			return;
		}
		// The desktop's panel: opening a closed group opens its tool too, so a tool is one click.
		const group = page.locator('#group-detail');
		await group.evaluate((g) => {
			for (const d of g.querySelectorAll('details')) d.open = false;
			g.open = false;
		});
		await group.locator('summary').first().click();
		if (!(await group.locator('details[open]').count())) throw new Error('opening Detail opened none of its tools');
	});
	await step('focus peaking', async () => {
		// On a phone it has its own button on the photo, a second tap turning it off; on a desktop, its chip.
		const peak = await visible(page.getByRole('button', { name: 'Focus peaking', exact: true }));
		await peak.click();
		if ((await peak.getAttribute('aria-pressed')) !== 'true') throw new Error('focus peaking did not turn on');
		await peak.click();
		if ((await peak.getAttribute('aria-pressed')) !== 'false') throw new Error('a second tap did not turn focus peaking off');
	});
	await step('crop', async () => {
		await section('Crop and straighten');
		// On a phone the proportions are folded into one pill: open it, then choose. A desktop shows them as a row.
		const pill = page.locator('[aria-controls="crop-proportions"]');
		if (narrow) await (await visible(pill)).click();
		else if (await pill.count()) throw new Error('the desktop folds the crop proportions away');
		await (await visible(page.getByRole('radio', { name: '1:1' }))).click();
		await set('geo-angle', 2);
	});
	await step('lens', async () => {
		await section('Lens');
		// A switch, one chip lit while it is on (docs/UI.md, "Interaction rules").
		const toggle = await visible(page.getByRole('button', { name: 'Lens correction', exact: true }));
		if (toggle && (await toggle.getAttribute('aria-pressed')) === 'true') await set('lens-distortion', 80).catch(() => {});
	});
	await step('a folded help keeps its links out of the tab order', async () => {
		// Defringe's help is longer than its line: folded, its ⓘ past the line can't be reached by keyboard (`inert`),
		// as the eye can't see it; opened, it can; folded again, it can't (the bug: Tab reached links no one could see).
		const fold = await visible(page.locator('details', { has: page.locator('summary', { hasText: /^Defringe$/ }) }));
		if (!fold) throw new Error('no Defringe fold in Lens');
		if (!(await fold.evaluate((d) => d.open))) await fold.locator('summary').click();
		const reach = () =>
			fold.evaluate((d) => {
				const b = d.querySelector('button[aria-label="What is a colour fringe?"]');
				if (!b) return null;
				b.focus();
				const focused = document.activeElement === b;
				b.blur();
				const p = b.closest('p');
				return { focused, inert: !!b.closest('[inert]'), clipped: p.scrollHeight > p.clientHeight + 1 };
			});
		const toggle = fold.locator('button[aria-expanded]').last();
		const folded = await reach();
		if (!folded) throw new Error("no ⓘ in Defringe's help");
		if (!folded.clipped) throw new Error("Defringe's help fits its line: nothing is folded to check");
		if (folded.focused || !folded.inert) throw new Error(`a folded help's ⓘ is reachable by keyboard (${JSON.stringify(folded)})`);
		await toggle.click();
		const open = await reach();
		if (!open.focused || open.inert) throw new Error(`an opened help's ⓘ can't be reached (${JSON.stringify(open)})`);
		await toggle.click();
		const again = await reach();
		if (again.focused || !again.inert) throw new Error(`folded again, its ⓘ is still reachable (${JSON.stringify(again)})`);
	});
	await step('undo and redo', async () => {
		await click('Undo');
		await click('Redo');
	});
	await step('save', async () => {
		// Edits save themselves a few seconds after a change; ⌘S / Ctrl+S saves now. The status line says when.
		await page.keyboard.press('ControlOrMeta+s');
		await page.waitForFunction(() => [...document.querySelectorAll('[role=status]')].some((b) => b.textContent?.trim() === 'Saved'), null, { timeout: 15000 });
	});
	await step('history', async () => {
		await section('History');
		await page.getByText('Loading history…').waitFor({ state: 'detached', timeout: 15000 }).catch(() => {});
	});
	await step('copy and paste look', async () => {
		// Copy takes the sections chosen last time at once; "…" beside it chooses them.
		await click('Copy');
		await click('Paste');
		await click('Choose what to copy');
		await click('Copy these');
	});
	const saved = (await state()).edit;

	// Versions: back to the original, then open the saved version again.
	const versions = {};
	const headBecomes = async (id) => {
		for (let t = 0; t < 150; t++) {
			const s = await state();
			if (s.head === id) return s;
			await new Promise((r) => setTimeout(r, 100));
		}
		throw new Error(`head never became ${id}`);
	};
	/** Key order isn't part of an edit's meaning. */
	const canonical = (v) => JSON.stringify(v, (_, x) => (x && typeof x === 'object' && !Array.isArray(x) ? Object.fromEntries(Object.entries(x).sort(([a], [b]) => a.localeCompare(b))) : x));
	/** What the Exposure slider shows once it reads `want` (the Light section is opened to see it). */
	const shownExposure = async (want) => {
		await section('Light');
		await page.waitForFunction((w) => document.querySelector('[role=slider]#exposure')?.getAttribute('aria-valuenow') === w, want, { timeout: 5000 });
		return Number(await (await visible(page.getByRole('slider', { name: 'Exposure' }))).getAttribute('aria-valuenow'));
	};
	await step('back to original', async () => {
		await section('History');
		await click('Back to original');
		versions.original = (await headBecomes('original')).edit.exposure.ev;
		versions.originalShown = await shownExposure('0');
	});
	await step('open the saved version', async () => {
		await section('History');
		const history = await (await page.request.get(`${base}/api/assets/${key}/history`)).json();
		const savedNode = history.nodes.filter((n) => n.kind === 'save').at(-1);
		const row = await visible(page.getByRole('button', { name: /Exposure \+0\.50 EV/ }));
		if (!row) throw new Error('no history row for the saved version');
		// On a computer a double tap on a row opens that version (its actions, Open among them, open under it on one
		// tap); on a phone a tap opens it, as in the phone app (its actions are in its ⋯ menu).
		if (narrow) await row.click();
		else await row.dblclick();
		const now = await headBecomes(savedNode.id);
		versions.reopened = canonical(now.edit) === canonical(savedNode.edit);
		versions.reopenedShown = await shownExposure('0.5');
	});

	console.log(JSON.stringify({ mode, layout: narrow ? 'narrow' : 'wide', steps, versions, edit: saved }, null, 1));
} catch (e) {
	log('FAIL', e.message);
	process.exitCode = 1;
} finally {
	await browser.close();
}
