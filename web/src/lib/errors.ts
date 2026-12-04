// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// What went wrong, as a sentence a person can act on (docs/UX-PLAN.md, B5): the server's or the browser's own words
// are kept, inside a sentence that says what failed. Pure, tested in editor.test.mjs.

/** An error's status, when it came from the server (`HttpError`), and its message. */
type Failure = { status?: number; message?: string } | string | null | undefined;

export function sentence(e: unknown): string {
	const f = (typeof e === 'string' ? { message: e } : (e as Failure & object) ?? {}) as { status?: number; message?: string };
	const msg = (f.message ?? String(e)).trim();
	// LibRaw's own refusal, as the decoder words it.
	const libraw = msg.match(/^LibRaw:\s*(.+)$/s);
	if (libraw) return `LibRaw, which reads RAW files, can't read this one: ${libraw[1]}`;
	if (/^(Failed to fetch|NetworkError|Load failed)/i.test(msg)) return "Tonalité's server didn't answer. Check the connection, then try again.";
	if (f.status === 404) return `Not found: the photo may have been moved or removed (${msg}).`;
	if (f.status === 413) return `That file is larger than this server accepts (${msg}).`;
	if (f.status && f.status >= 500) return `The server ran into a problem (${f.status}): ${msg}`;
	return msg;
}
