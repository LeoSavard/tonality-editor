// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
/**
 * Film stocks as data (module `film`; DESIGN.md §7, "Stocks"; docs/STOCKS.md): the stock files this install has
 * imported, importing another, and each one's model for the packer. Tonalité ships no stock. A stock's model —
 * its sensitivity and fitted curve — is derived on the server from its file and fetched once per page.
 *
 * A colour stock's chain is its file's too, but it is measured through two standards Tonalité doesn't carry and
 * the browser never sees: the server, where its operator has supplied them, reduces them to a profile (the slide's
 * colours over its layers' log H) and serves that. An install without them renders no colour stock.
 */
import type { SlideModel } from '$lib/generated/stock/SlideModel';
import type { StockModel } from '$lib/generated/stock/StockModel';
import type { Sheet } from '$lib/generated/stock/Sheet';

/** Mirrors `tonality_api::stocks::StockInfo`. */
export type StockInfo = { id: string; name: string; maker: string; kind: 'black-and-white' | 'colour'; sheet: Sheet };

/** Black and white's film classes (`tonality_color::spectral::film_sensitivity`): built in, never a stock. */
export const CLASSES = ['panchromatic', 'panchromatic-extended', 'orthochromatic', 'blue-sensitive'];

/** A colour stock ready to render: its model for the packer, its profile's response table for the GPU. */
export type Slide = { model: SlideModel; response: Float32Array };

/** A stock in hand: black and white's model, or a colour stock; `colour-unmeasured` is a colour stock whose file
 *  is here but which this install can't render, for want of the standards. */
type Kept = { mono: StockModel } | { slide: Slide } | 'colour-unmeasured' | 'loading' | 'missing';
const models = new Map<string, Kept>();

/** `SCSL`, little-endian, and the format `tonality_color::slide::SlideProfile::to_bytes` writes. */
const PROFILE_MAGIC = 0x4c534353;
const PROFILE_VERSION = 1;

/** A profile's response table: megabytes, fetched once per stock. */
async function response(id: string, side: number): Promise<Float32Array> {
	const r = await fetch(`/api/stocks/${encodeURIComponent(id)}/profile`);
	if (!r.ok) throw new Error(`${r.status}`);
	const bytes = await r.arrayBuffer();
	const head = new DataView(bytes);
	const entries = side ** 3 * 4;
	if (bytes.byteLength !== 32 + entries * 4 || head.getUint32(0, true) !== PROFILE_MAGIC || head.getUint32(4, true) !== PROFILE_VERSION || head.getUint32(8, true) !== side) throw new Error('not this stock\'s profile');
	return new Float32Array(bytes, 32, entries);
}

/** Who waits for a stock on its way: the editor's packer, and the section that names it. */
const waiting = new Map<string, (() => void)[]>();

/** Fetch `id` unless it is in hand or on its way; `ready` once it lands or is known missing, for everyone who asked meanwhile. */
function load(id: string, ready: () => void) {
	if (models.get(id) === 'loading') waiting.get(id)?.push(ready);
	if (models.has(id)) return;
	models.set(id, 'loading');
	const told = [ready];
	waiting.set(id, told);
	fetch(`/api/stocks/${encodeURIComponent(id)}`)
		.then(async (r) => {
			if (!r.ok) throw new Error(`${r.status}`);
			const body: { kind: string; model?: StockModel | null; slide?: SlideModel | null } = await r.json();
			if (body.model) models.set(id, { mono: body.model });
			else if (body.slide) models.set(id, { slide: { model: body.slide, response: await response(id, body.slide.side) } });
			else if (body.kind === 'colour') models.set(id, 'colour-unmeasured');
			else throw new Error('no model');
		})
		.catch(() => models.set(id, 'missing'))
		.finally(() => {
			if (waiting.get(id) === told) waiting.delete(id);
			for (const tell of told) tell();
		});
}

export async function list(): Promise<StockInfo[]> {
	const r = await fetch('/api/stocks');
	return r.ok ? r.json() : [];
}

/** Import a stock file; the server's reason on refusal (which quantity, which range). */
export async function importStock(file: File): Promise<StockInfo> {
	const r = await fetch('/api/stocks', { method: 'POST', headers: { 'content-type': 'application/json' }, body: await file.arrayBuffer() });
	if (!r.ok) throw new Error((await r.text()) || `${r.status}`);
	const info: StockInfo = await r.json();
	// A corrected file under the same id: its model is fetched again.
	models.delete(info.id);
	return info;
}

export async function removeStock(id: string): Promise<void> {
	models.delete(id);
	await fetch(`/api/stocks/${id}`, { method: 'DELETE' });
}

/** The file exactly as it was imported. */
export const fileUrl = (id: string) => `/api/stocks/${encodeURIComponent(id)}/file`;

/** Whether this install can't render such a stock: an edit made where it could be, opened where it can't. */
export function isMissing(id: string): boolean {
	const m = models.get(id);
	return m === 'missing' || m === 'colour-unmeasured';
}

/** Whether the stock's file is here but can't be rendered: a colour stock, and no standards to measure it through. */
export function isUnmeasured(id: string): boolean {
	return models.get(id) === 'colour-unmeasured';
}

/** Whether the stock is in hand, of either kind: what an edit that names it waits for. */
export function inHand(id: string, ready: () => void): boolean {
	load(id, ready);
	return typeof models.get(id) === 'object';
}

/**
 * The stock the edit's black and white names, for the packer, which runs while a slider moves and cannot wait:
 * in hand, or `null` — fetched then, with `ready` called once it lands or is known missing, so the editor
 * draws again. A film class is no stock.
 */
export function stockFor(film: string | undefined, ready: () => void): StockModel | null {
	if (!film || CLASSES.includes(film)) return null;
	load(film, ready);
	const m = models.get(film);
	return typeof m === 'object' && 'mono' in m ? m.mono : null;
}

/** The colour stock the edit's film rendering names, as `stockFor`: in hand with its profile, or `null`. */
export function slideFor(stock: string | undefined, ready: () => void): Slide | null {
	if (!stock) return null;
	load(stock, ready);
	const m = models.get(stock);
	return typeof m === 'object' && 'slide' in m ? m.slide : null;
}
