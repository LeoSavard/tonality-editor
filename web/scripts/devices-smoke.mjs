// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Devices (module `devices`, docs/DEVICES.md): a phone paired from Settings → Devices, its token tried, then removed.
// The pairing code is read off the page and traded as the phone app trades it; requests carry the header a proxy in
// front adds (`X-Forwarded-Proto: https`), as on a real install.
//
//   node web/scripts/devices-smoke.mjs <base-url>
//
// Run inside the dev container with --network host, against `./dev/serve` with the module built in.
import { chromium } from 'playwright';

const base = process.argv[2];
if (!base) throw new Error('usage: devices-smoke.mjs <base-url>');
const steps = [];
const check = (ok, what) => {
	if (!ok) throw new Error(`failed: ${what}`);
	steps.push(what);
};
const proxied = { 'x-forwarded-proto': 'https' };
const device = (path, init = {}) => fetch(`${base}${path}`, { ...init, headers: { ...proxied, ...init.headers } });
const pair = (code) =>
	device('/api/device/pair', {
		method: 'POST',
		headers: { 'content-type': 'application/json' },
		body: JSON.stringify({ code, name: 'Smoke phone' })
	});
const capabilities = (token) => device('/api/device/capabilities', { headers: token ? { authorization: `Bearer ${token}` } : {} });

const browser = await chromium.launch({ headless: true, args: ['--no-sandbox'] });
try {
	const caps = await (await fetch(`${base}/api/capabilities`)).json();
	check(caps.modules?.includes('devices'), 'the server reports the module');
	check((await capabilities()).status === 401, 'a device route without a token is refused');

	const page = await browser.newPage();
	await page.goto(`${base}/settings`, { waitUntil: 'networkidle' });
	const section = page.locator('section[aria-labelledby="devices-heading"]');
	await section.getByRole('button', { name: 'Connect a phone' }).click();
	const code = (await section.locator('dd').nth(1).innerText()).trim();
	check(/^[0-9a-f]{32}$/.test(code), 'Connect a phone shows a pairing code');
	check(await section.getByRole('img', { name: /QR code/ }).isVisible(), 'and its QR code');

	const paired = await pair(code);
	check(paired.ok, 'the code pairs');
	const { token, deviceId } = await paired.json();
	check((await pair(code)).status === 401, 'once');
	const mine = await capabilities(token);
	check(mine.ok && (await mine.json()).device?.id === deviceId, 'the token reaches the device routes');

	await section.getByText('Smoke phone').waitFor({ timeout: 10000 });
	check(!(await section.getByRole('group', { name: 'Pairing code' }).isVisible()), 'Settings lists the phone and puts the code away');
	await page.reload({ waitUntil: 'networkidle' });
	await section.getByText(/last used/).waitFor({ timeout: 10000 });
	check(true, 'with its last use');

	page.once('dialog', (d) => d.accept());
	await section.getByRole('button', { name: 'Remove Smoke phone' }).click();
	await section.getByText('Smoke phone').waitFor({ state: 'detached', timeout: 10000 });
	check((await capabilities(token)).status === 401, 'removed, its token stops working');
	console.log(steps.map((s) => `ok  ${s}`).join('\n'));
} finally {
	await browser.close();
}
