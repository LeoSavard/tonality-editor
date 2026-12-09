// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// A RAW decoded in the browser (docs/SERVERLESS.md): LibRaw, built for the browser, unpacks the sensor data in
// a worker; the server's own ingest shaders then develop it to a proxy on the device's GPU (`$lib/gpu/ingest`).
import type { Mosaic } from '$lib/gpu/ingest';
import { LIBRAW_URL } from './raw-url';

/** What `scw_info` reports (web/libraw/wasm_api.cpp). `color` is `tonality_color::camera::LibrawColor`. */
export type RawInfo = {
	width: number;
	height: number;
	flip: number;
	colors: number;
	filters: number;
	iso: number;
	shutter: number;
	aperture: number;
	focalLen: number;
	timestamp: number;
	make: string;
	model: string;
	lens: string;
	/** A DNG's DefaultCrop in the visible area (`width` × `height`): x, y, width, height; width 0 for none. */
	crop?: [number, number, number, number];
	color: unknown;
};

/** A decode: the sensor's mosaic, or null for a RAW with none (sRAW, linear DNG, Foveon), or why it failed. */
export type RawResult = { info: RawInfo; mosaic: Mosaic | null; error?: undefined } | { error: string; info?: undefined; mosaic?: undefined };

/** Whether this deployment can unpack a RAW on the device: the build includes LibRaw for the browser. Asked once a page. */
export async function rawOnDevice(): Promise<boolean> {
	// Without the module the path still answers 200, with the main app's page: the type is what says.
	available ??= fetch(LIBRAW_URL, { method: 'HEAD' })
		.then((r) => r.ok && /javascript/.test(r.headers.get('content-type') ?? ''))
		.catch(() => false);
	return available;
}
let available: Promise<boolean> | undefined;

let worker: Worker | undefined;

/** Unpack a RAW's bytes off the main thread. The bytes are copied to the worker; `bytes` stays usable here. */
export function decodeRaw(bytes: ArrayBuffer): Promise<RawResult> {
	worker ??= new Worker(new URL('./raw.worker.ts', import.meta.url), { type: 'module' });
	const w = worker;
	return new Promise((resolve) => {
		w.onmessage = (e: MessageEvent<RawResult>) => resolve(e.data);
		w.onerror = (e) => resolve({ error: e.message || 'the RAW decoder failed to start' });
		const copy = bytes.slice(0);
		w.postMessage(copy, [copy]);
	});
}
