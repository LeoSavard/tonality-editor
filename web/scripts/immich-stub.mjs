// SPDX-License-Identifier: Apache-2.0
// A stand-in for Immich's HTTP API (module `immich`), for the smoke scripts: the few endpoints Sidecar calls,
// answered for two made-up users, so sign-in and the rest are tested without an Immich, and never by writing to
// a real one. It knows nothing of Immich's code (AGPL-3.0): only the shapes of its documented responses.
//
//   node web/scripts/immich-stub.mjs [port]      default 18283; keys `stub-key-a` and `stub-key-b`
import http from 'node:http';

const port = Number(process.argv[2] ?? 18283);
const USERS = {
	'stub-key-a': { id: '00000000-0000-4000-8000-00000000000a', name: 'Alice Stub', email: 'alice@example.invalid', isAdmin: true, storageLabel: 'alice' },
	'stub-key-b': { id: '00000000-0000-4000-8000-00000000000b', name: 'Bob Stub', email: 'bob@example.invalid', isAdmin: false, storageLabel: null }
};

const send = (res, status, body) => {
	res.writeHead(status, { 'content-type': 'application/json' });
	res.end(JSON.stringify(body));
};

http
	.createServer((req, res) => {
		const user = USERS[req.headers['x-api-key']];
		if (!user) return send(res, 401, { message: 'Invalid API key', statusCode: 401 });
		const url = new URL(req.url, 'http://stub');
		if (req.method === 'GET' && url.pathname === '/api/users/me') return send(res, 200, user);
		send(res, 404, { message: `not in the stub: ${req.method} ${url.pathname}` });
	})
	.listen(port, '0.0.0.0', () => console.log(`immich stub on :${port}`));
