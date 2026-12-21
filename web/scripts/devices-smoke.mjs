// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Devices (module `devices`, docs/DEVICES.md): a phone paired from Settings → Devices, its token tried, then removed.
// The pairing code is read off the page and traded as the phone app trades it; requests carry the header a proxy in
// front adds (`X-Forwarded-Proto: https`), as on a real install. Given a RAW, the phone uploads it, claims it, and
// fetches its model masks (module `masks`): the sky's where the photo has one, else its depth.
//
//   node web/scripts/devices-smoke.mjs <base-url> [raw]
//
// Run inside the dev container with --network host, against `./dev/serve` with the module built in.
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { basename } from 'node:path';
import { chromium } from 'playwright';

const [base, raw] = process.argv.slice(2);
if (!base) throw new Error('usage: devices-smoke.mjs <base-url> [raw]');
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
	const mineJson = await mine.json();
	check(mine.ok && mineJson.device?.id === deviceId, 'the token reaches the device routes');

	if (raw) {
		const bearer = { authorization: `Bearer ${token}` };
		const bytes = readFileSync(raw);
		const key = createHash('sha1').update(bytes).digest('hex');
		const masks = () => device(`/api/device/assets/${key}/masks`, { headers: bearer });
		check((await masks()).status === 404, 'a photo the phone has not proved is not found');
		const put = (k) =>
			device(`/api/device/assets/${k}?name=${encodeURIComponent(basename(raw))}`, { method: 'PUT', headers: bearer, body: bytes });
		check((await put('0'.repeat(40))).status === 422, 'an upload under another key is refused');
		const up = await put(key);
		const held = await up.json();
		check(up.status === 201 && held.uploaded && held.size === bytes.length, 'the RAW uploads under its SHA-1');
		const claimed = await (await device(`/api/device/assets/${key}/claim`, { method: 'POST', headers: bearer })).json();
		const answer = createHash('sha256').update(claimed.nonce).update(bytes).digest('hex');
		const answered = await device(`/api/device/assets/${key}/claim/answer`, {
			method: 'POST',
			headers: { ...bearer, 'content-type': 'application/json' },
			body: JSON.stringify({ nonce: claimed.nonce, answer })
		});
		check(claimed.proved && answered.ok, 'a claim is answered from the file');
		if (mineJson.masks?.assets) {
			const set = await (await masks()).json();
			// Without the model add-ons installed, the server says the masks aren't available rather than failing.
			if (set.available) check(set.names.includes('depth') && set.madeBy?.subject, 'its masks, with depth and who made the subject');
			else check(set.available === false, 'its masks: none here without the model add-ons, said plainly');
			if (set.available) {
				const name = set.names.includes('sky') ? 'sky' : 'depth';
				const png = await device(`/api/device/assets/${key}/masks/${name}`, { headers: bearer });
				const head = new Uint8Array(await png.arrayBuffer()).slice(0, 4);
				check(png.ok && png.headers.get('content-type') === 'image/png' && head[1] === 0x50, `its ${name} mask, a PNG`);
			}
		}
		check((await device(`/api/device/assets/${key}`, { method: 'DELETE', headers: bearer })).status === 204, 'forgotten');
		check((await masks()).status === 404, 'then not found');
	}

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
