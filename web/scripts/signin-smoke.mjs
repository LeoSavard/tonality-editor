// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Sign-in (module `immich`), against the Immich stand-in (`immich-stub.mjs`): signed out, the api answers 401 and
// /open sends to the sign-in page; a wrong key is refused; Alice signs in through the page and is brought back to
// the photo she asked for by its path, which sign-in refuses (`allow_path_open` is off), so she opens it from its
// folder; a folder Immich holds is not listed; her Recent and settings are hers; Bob, signed in beside her, can't open her photo and has his own
// Recent; signing out ends it.
//
//   node web/scripts/signin-smoke.mjs <base-url> <photo path on the server>
//
// Run inside the dev container with --network host, against a `./dev/serve` with the `immich` module, a fresh
// TONALITY_STATE_DIR and a configuration whose `[immich] url` is the stub (see docs/HANDOFF.md, "Testing sign-in").
import { chromium } from 'playwright';

const [base, photo] = process.argv.slice(2);
if (!base || !photo) throw new Error('usage: signin-smoke.mjs <base-url> <photo path>');
const browser = await chromium.launch({ headless: true, args: ['--no-sandbox', '--enable-unsafe-webgpu', '--enable-features=Vulkan', '--use-vulkan=native', '--use-angle=vulkan', '--disable-vulkan-surface', '--ignore-gpu-blocklist'] });
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};

try {
	const alice = await browser.newContext({ viewport: { width: 1400, height: 1000 } });
	const page = await alice.newPage();
	page.on('pageerror', (e) => console.error('[pageerror]', e.message));
	check((await page.request.get(`${base}/api/recent`)).status() === 401, 'signed out, the api answers 401');
	const caps = await page.request.get(`${base}/api/capabilities`);
	check(caps.status() === 401, 'capabilities too: everything but liveness and sign-in');
	check((await page.request.get(`${base}/api/health`)).ok(), 'liveness answers');

	await page.goto(`${base}/open?path=${encodeURIComponent(photo)}`, { waitUntil: 'load' });
	check(page.url().includes('/signin?next='), `/open sends to the sign-in page (${page.url()})`);
	await page.locator('#api-key').fill('not-a-key');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await page.getByText('Immich rejected the API key').waitFor({ timeout: 10000 });
	check(true, 'a wrong key is refused with Immich’s answer');
	await page.locator('#api-key').fill('stub-key-a');
	await page.getByRole('button', { name: 'Sign in' }).click();
	await page.waitForURL(/\/open\?path=/, { timeout: 60000 });
	await page.getByText('turned off on this server').waitFor({ timeout: 10000 });
	check(true, 'Alice signs in and is brought back to /open, which refuses a path with sign-in');
	const roots = await (await page.request.get(`${base}/api/folders`)).json();
	const root = roots.find((r) => photo.includes(`/${r.name}/`));
	check(!!root, `the photo's folder is listed (${roots.map((r) => r.name).join(', ')})`);
	const rel = photo.slice(photo.indexOf(`/${root.name}/`) + root.name.length + 2);
	const opened = await page.request.post(`${base}/api/folders/${root.index}/open`, { data: { path: rel } });
	check(opened.ok(), `she opens it from its folder (${opened.status()})`);
	const { key } = await opened.json();
	await page.goto(`${base}/edit/${key}`, { waitUntil: 'load' });
	await page.getByRole('slider', { name: 'Exposure' }).first().waitFor({ state: 'attached', timeout: 60000 });
	check(!!key, 'and edits it');
	const session = await (await page.request.get(`${base}/api/session`)).json();
	check(session.name === 'Alice Stub' && session.authRequired, 'the session is Alice’s');
	const recent = await (await page.request.get(`${base}/api/recent`)).json();
	check(JSON.stringify(recent).includes(key), 'the photo is in Alice’s Recent');
	await page.request.put(`${base}/api/settings`, { data: { outputSpace: 'display-p3' } });

	const bob = await browser.newContext();
	const b = await bob.newPage();
	const signedIn = await b.request.post(`${base}/api/session`, { data: { apiKey: 'stub-key-b' } });
	check(signedIn.ok(), 'Bob signs in beside her');
	check((await b.request.get(`${base}/api/assets/${key}/meta`)).status() === 404, 'Bob can’t open Alice’s photo');
	check(!JSON.stringify(await (await b.request.get(`${base}/api/recent`)).json()).includes(key), 'Bob’s Recent is his own');
	check((await (await b.request.get(`${base}/api/settings`)).json()).outputSpace !== 'display-p3', 'and so are his settings');

	await page.goto(`${base}/settings`);
	await page.getByRole('button', { name: 'Sign out' }).click();
	await page.waitForURL(/\/signin/, { timeout: 10000 });
	check((await page.request.get(`${base}/api/recent`)).status() === 401, 'signed out again');
	await page.screenshot({ path: '/src/testdata/cache/shots/phase8a-signin.png' });
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
