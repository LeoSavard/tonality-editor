// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * A clip's sound as the timeline draws it (module `video-editor`; the phone's `Waveforms.swift`): its loudest sample
 * in each fiftieth of a second, asked of the server once per clip (`GET /api/video/clips/{key}/peaks`) and kept
 * while the page lives. `Tracks.svelte` draws a flat line until a clip's peaks are here.
 */

/** A clip's peaks: `rate` a second, each from 0 to 1; none for a clip without sound, or one that couldn't be read. */
export type Peaks = { rate: number; peaks: Float32Array };

/** The server's bytes (0 to 255) as peaks from 0 to 1. */
export function decode(bytes: Uint8Array, rate: number): Peaks {
	const peaks = new Float32Array(bytes.length);
	for (let i = 0; i < bytes.length; i++) peaks[i] = bytes[i] / 255;
	return { rate: rate > 0 ? rate : 50, peaks };
}

const known = new Map<string, Peaks>();
const asked = new Set<string>();
const listeners = new Set<(key: string) => void>();

/** Told each time a clip's peaks arrive; the answer stops it. */
export function arrived(listener: (key: string) => void): () => void {
	listeners.add(listener);
	return () => listeners.delete(listener);
}

async function read(key: string, fetcher: typeof fetch): Promise<Peaks> {
	const r = await fetcher(`/api/video/clips/${key}/peaks`);
	if (!r.ok) throw new Error(String(r.status));
	return decode(new Uint8Array(await r.arrayBuffer()), Number(r.headers.get('x-peaks-rate')));
}

/** The clip's peaks, asked for the first time they are wanted: `null` until they are here. A clip the server can't
 *  read is drawn flat, and asked for again only by another page. */
export function peaksOf(key: string, fetcher: typeof fetch = fetch): Peaks | null {
	const have = known.get(key);
	if (have) return have;
	if (!asked.has(key)) {
		asked.add(key);
		read(key, fetcher)
			.catch(() => decode(new Uint8Array(0), 50))
			.then((p) => {
				known.set(key, p);
				for (const l of listeners) l(key);
			});
	}
	return null;
}

/** Peaks given rather than asked for: a page that shows a fixed timeline (the tracks' own trial page), and tests. */
export function give(key: string, p: Peaks): void {
	known.set(key, p);
	asked.add(key);
	for (const l of listeners) l(key);
}
