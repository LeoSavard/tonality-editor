// SPDX-License-Identifier: Apache-2.0
import { goto } from '$app/navigation';

export class HttpError extends Error {
	constructor(
		readonly status: number,
		message: string,
		readonly body?: unknown
	) {
		super(message);
	}
}

/** fetch that turns error bodies into messages, and sends a signed-out visitor to sign in (module `immich`; the
 *  core has no sign-in and never answers 401). */
export async function api(path: string, init?: RequestInit): Promise<Response> {
	const r = await fetch(path, init);
	if (r.status === 401) {
		await goto(`/signin?next=${encodeURIComponent(location.pathname + location.search)}`);
		throw new HttpError(401, 'Signed out');
	}
	if (!r.ok && r.status !== 412) {
		const text = await r.text();
		throw new HttpError(r.status, text || r.statusText);
	}
	return r;
}
