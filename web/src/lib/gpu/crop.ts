// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Where a DNG's DefaultCrop lands in the demosaic's output: `crop_region` in crates/engine/src/ingest.rs, ported
// line for line (a change to one is a change to the other). Its own module so the tests can import it without the
// WGSL `ingest.ts` pulls in.

/** `[x, y, width, height]`. */
export type Rect = [number, number, number, number];

/**
 * The part of the demosaic's output that is `crop` (in the mosaic), or null for all of it. The output starts at the
 * mosaic's `offset` (the phase crop) and has one pixel per `scale` × `scale` block of the mosaic (3 for an X-Trans
 * proxy), so the crop keeps the output pixels whose block lies inside it.
 */
export function cropRegion(crop: Rect | null | undefined, offset: [number, number], scale: number, out: [number, number]): Rect | null {
	if (!crop) return null;
	const [x, y, w, h] = crop;
	const first = (c: number, i: number) => Math.ceil(Math.max(0, c - offset[i]) / scale);
	const end = (c: number, i: number) => Math.min(Math.floor(Math.max(0, c - offset[i]) / scale), out[i]);
	const [x0, y0, x1, y1] = [first(x, 0), first(y, 1), end(x + w, 0), end(y + h, 1)];
	const region: Rect = [x0, y0, Math.max(0, x1 - x0), Math.max(0, y1 - y0)];
	const whole = x0 === 0 && y0 === 0 && region[2] === out[0] && region[3] === out[1];
	return region[2] > 0 && region[3] > 0 && !whole ? region : null;
}
