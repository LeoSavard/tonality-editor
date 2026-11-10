// SPDX-License-Identifier: Apache-2.0

export class HttpError extends Error {
	constructor(
		readonly status: number,
		message: string,
		readonly body?: unknown
	) {
		super(message);
	}
}

/** fetch that turns error bodies into messages. */
export async function api(path: string, init?: RequestInit): Promise<Response> {
	const r = await fetch(path, init);
	if (!r.ok && r.status !== 412) {
		const text = await r.text();
		throw new HttpError(r.status, text || r.statusText);
	}
	return r;
}
