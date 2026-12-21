// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A stand-in for Immich's HTTP API (module `immich`), for the smoke scripts: the few endpoints Tonalité calls,
// answered for two made-up users, so sign-in and the rest are tested without an Immich and never by writing to a
// real one. It knows nothing of Immich's code (AGPL-3.0): only the shapes of its documented responses.
//
//   node web/scripts/immich-stub.mjs [port] [library dir]
//
// Keys `stub-key-a` (Alice, an admin) and `stub-key-b` (Bob). Alice's library is `[library dir]/alice/…` as the
// configuration mounts it, which Immich calls `/data/library/alice/…`; every RAW or JPEG there is one of her
// assets, its checksum its SHA-1. Bob has none. What Tonalité sends back — uploads, stacks, sidecar discovery — is
// recorded for `GET /stub/log` (an upload is also filed under `<user>/uploads/` and becomes an asset), and `POST /stub/move?id=…&to=…` moves an asset as a storage template would.
import http from 'node:http';
import crypto from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

const port = Number(process.argv[2] ?? 18283);
const library = process.argv[3];
const PREFIX = '/data/library';
const USERS = {
	'stub-key-a': { id: '00000000-0000-4000-8000-00000000000a', name: 'Alice Stub', email: 'alice@example.invalid', isAdmin: true, storageLabel: 'alice' },
	'stub-key-b': { id: '00000000-0000-4000-8000-00000000000b', name: 'Bob Stub', email: 'bob@example.invalid', isAdmin: false, storageLabel: null }
};
const log = [];

const uuid = (s) => {
	const h = crypto.createHash('sha1').update(s).digest('hex');
	return `${h.slice(0, 8)}-${h.slice(8, 12)}-4${h.slice(13, 16)}-8${h.slice(17, 20)}-${h.slice(20, 32)}`;
};

/** Alice's assets: every photo under `<library>/alice`, its id derived from the path it was first found at. */
const assets = new Map();
if (library && fs.existsSync(path.join(library, 'alice'))) {
	const walk = (dir) => {
		for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
			const p = path.join(dir, e.name);
			if (e.isDirectory()) walk(p);
			else if (/\.(nef|arw|cr2|cr3|raf|dng|heic|jpe?g)$/i.test(e.name)) {
				const rel = path.relative(library, p);
				const id = uuid(rel);
				const checksum = crypto.createHash('sha1').update(fs.readFileSync(p)).digest('hex');
				assets.set(id, { id, file: p, originalPath: `${PREFIX}/${rel}`, originalFileName: e.name, checksum, owner: 'stub-key-a', localDateTime: '2026-10-27T18:00:00.000Z' });
			}
		}
	};
	walk(path.join(library, 'alice'));
}

const asJson = ({ id, originalPath, originalFileName, localDateTime }) => ({ id, originalPath, originalFileName, localDateTime, stack: null });
const send = (res, status, body, type = 'application/json') => {
	res.writeHead(status, { 'content-type': type });
	res.end(type === 'application/json' ? JSON.stringify(body) : body);
};
const read = (req) =>
	new Promise((ok) => {
		const chunks = [];
		req.on('data', (c) => chunks.push(c));
		req.on('end', () => ok(Buffer.concat(chunks)));
	});
/** The bytes of a multipart body's file part: what follows the headers of the part that has a `filename`. */
const filePart = (raw, contentType) => {
	const boundary = contentType?.match(/boundary=("?)([^";]+)\1/)?.[2];
	const head = raw.indexOf('filename="');
	if (!boundary || head < 0) return null;
	const start = raw.indexOf('\r\n\r\n', head) + 4;
	const end = raw.indexOf(`\r\n--${boundary}`, start);
	return start >= 4 && end >= start ? raw.subarray(start, end) : null;
};
/** A 1 × 1 JPEG: what Immich's thumbnail endpoint is for here. */
const PIXEL = Buffer.from('/9j/4AAQSkZJRgABAQAAAQABAAD/2wBDAAgGBgcGBQgHBwcJCQgKDBQNDAsLDBkSEw8UHRofHh0aHBwgJC4nICIsIxwcKDcpLDAxNDQ0Hyc5PTgyPC4zNDL/wAALCAABAAEBAREA/8QAFAABAAAAAAAAAAAAAAAAAAAACf/EABQQAQAAAAAAAAAAAAAAAAAAAAD/2gAIAQEAAD8AKp//2Q==', 'base64');

http
	.createServer(async (req, res) => {
		const url = new URL(req.url, 'http://stub');
		if (url.pathname === '/stub/log') return send(res, 200, log);
		if (url.pathname === '/stub/assets') return send(res, 200, [...assets.values()].map((a) => ({ ...asJson(a), checksum: a.checksum })));
		if (url.pathname === '/stub/move' && req.method === 'POST') {
			const a = assets.get(url.searchParams.get('id'));
			const to = path.join(library, url.searchParams.get('to'));
			fs.mkdirSync(path.dirname(to), { recursive: true });
			fs.renameSync(a.file, to);
			if (fs.existsSync(`${a.file}.xmp`)) fs.renameSync(`${a.file}.xmp`, `${to}.xmp`);
			Object.assign(a, { file: to, originalPath: `${PREFIX}/${path.relative(library, to)}` });
			return send(res, 200, asJson(a));
		}
		const key = req.headers['x-api-key'];
		const user = USERS[key];
		if (!user) return send(res, 401, { message: 'Invalid API key', statusCode: 401 });
		const mine = [...assets.values()].filter((a) => a.owner === key);
		if (req.method === 'GET' && url.pathname === '/api/users/me') return send(res, 200, user);
		if (req.method === 'POST' && url.pathname === '/api/search/metadata') {
			const q = JSON.parse((await read(req)).toString() || '{}');
			const items = mine.filter(
				(a) =>
					(!q.checksum || a.checksum === q.checksum) &&
					(!q.originalPath || a.originalPath === q.originalPath) &&
					(!q.originalFileName || a.originalFileName.toLowerCase().includes(String(q.originalFileName).toLowerCase()))
			);
			return send(res, 200, { assets: { items: items.map(asJson), total: items.length } });
		}
		const m = url.pathname.match(/^\/api\/assets\/([0-9a-f-]{36})(\/thumbnail)?$/);
		if (m && req.method === 'GET') {
			const a = mine.find((x) => x.id === m[1]);
			if (!a) return send(res, 400, { message: 'Not found or no asset.read access', statusCode: 400 });
			return m[2] ? send(res, 200, PIXEL, 'image/jpeg') : send(res, 200, asJson(a));
		}
		if (req.method === 'POST' && url.pathname === '/api/assets') {
			const raw = await read(req);
			const name = raw.toString('latin1').match(/filename="([^"]+)"/)?.[1];
			const bytes = filePart(raw, req.headers['content-type']);
			const checksum = bytes && crypto.createHash('sha1').update(bytes).digest('hex');
			// The same bytes twice are one asset, as in Immich.
			const dup = checksum && mine.find((a) => a.checksum === checksum);
			if (dup) {
				log.push({ call: 'upload', user: user.name, fileName: name, bytes: raw.length, id: dup.id, duplicate: true });
				return send(res, 200, { id: dup.id, status: 'duplicate' });
			}
			const id = uuid(`upload:${log.length}:${name}`);
			log.push({ call: 'upload', user: user.name, fileName: name, bytes: raw.length, id });
			// Filed in the person's library the way a storage template would, so it can be opened from there.
			if (library && bytes && name) {
				const rel = path.join(user.storageLabel ?? user.id, 'uploads', path.basename(name));
				const file = path.join(library, rel);
				fs.mkdirSync(path.dirname(file), { recursive: true });
				fs.writeFileSync(file, bytes);
				assets.set(id, { id, file, originalPath: `${PREFIX}/${rel}`, originalFileName: path.basename(name), checksum, owner: key, localDateTime: new Date().toISOString() });
			}
			return send(res, 201, { id, status: 'created' });
		}
		if (req.method === 'POST' && url.pathname === '/api/assets/bulk-upload-check') {
			const q = JSON.parse((await read(req)).toString());
			const results = q.assets.map(({ id, checksum }) => {
				const held = mine.find((a) => a.checksum === checksum);
				return held ? { id, action: 'reject', reason: 'duplicate', assetId: held.id } : { id, action: 'accept' };
			});
			return send(res, 200, { results });
		}
		if (req.method === 'POST' && url.pathname === '/api/stacks') {
			const q = JSON.parse((await read(req)).toString());
			log.push({ call: 'stack', user: user.name, assetIds: q.assetIds });
			return send(res, 201, { id: uuid(`stack:${q.assetIds.join()}`), primaryAssetId: q.assetIds[0], assets: [] });
		}
		if (req.method === 'PUT' && url.pathname === '/api/jobs/sidecar') {
			if (!user.isAdmin) return send(res, 403, { message: 'Forbidden' });
			log.push({ call: 'tonality-discovery', user: user.name, body: JSON.parse((await read(req)).toString()) });
			return send(res, 200, {});
		}
		send(res, 404, { message: `not in the stub: ${req.method} ${url.pathname}` });
	})
	.listen(port, '0.0.0.0', () => console.log(`immich stub on :${port}, ${assets.size} assets`));
