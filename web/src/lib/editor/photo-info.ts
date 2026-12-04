// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Small readings of a photo for the editor's chrome: the camera line under its name, and the histogram the server
// sends with a preview. Pure, tested in editor.test.mjs.

export type CameraInfo = { make?: string; model?: string; iso: number; shutterS: number; aperture: number };

const shutter = (s: number) => (s >= 1 ? `${s}s` : `1/${Math.round(1 / s)}`);

/** The camera line, skipping whatever this file didn't record — plenty of JPEGs carry almost no EXIF. */
export const cameraLine = (info: CameraInfo): string =>
	[[info.make, info.model].filter(Boolean).join(' '), info.iso > 0 && `ISO ${info.iso}`, info.shutterS > 0 && shutter(info.shutterS), info.aperture > 0 && `f/${info.aperture}`]
		.filter(Boolean)
		.join(' · ');

export type Counts = { r: Uint32Array; g: Uint32Array; b: Uint32Array; luma: Uint32Array; clippedHigh: number; clippedLow: number; total: number };

/** The server's histogram (`x-histogram`: `histogram.wgsl`'s 1,026 counts, base64), as the GPU pass reports one. */
export function histogramFromHeader(b64: string | null): Counts | null {
	if (!b64) return null;
	const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
	if (bytes.byteLength !== 1026 * 4) return null;
	const v = new Uint32Array(bytes.buffer);
	const luma = v.slice(768, 1024);
	return { r: v.slice(0, 256), g: v.slice(256, 512), b: v.slice(512, 768), luma, clippedHigh: v[1024], clippedLow: v[1025], total: luma.reduce((a, x) => a + x, 0) };
}

/** A file name to fit one line: the middle goes, so both the start and the extension stay (`_D5N3…075.NEF`). */
export function middleEllipsis(name: string, max: number): string {
	if (name.length <= max) return name;
	const keep = max - 1;
	const tail = Math.min(Math.ceil(keep / 2), name.length);
	return `${name.slice(0, keep - tail)}…${name.slice(name.length - tail)}`;
}
