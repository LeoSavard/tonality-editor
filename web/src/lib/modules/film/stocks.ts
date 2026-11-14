// SPDX-License-Identifier: Apache-2.0
/**
 * Film stocks as data (module `film`; DESIGN.md §7, "Stocks"; docs/STOCKS.md): the stock files this install has
 * imported, importing another, and each one's model for the packer. Sidecar ships no stock. A stock's model —
 * its sensitivity and fitted curve — is derived on the server from its file and fetched once per page.
 */
import type { StockModel } from '$lib/generated/stock/StockModel';
import type { Sheet } from '$lib/generated/stock/Sheet';

/** Mirrors `sidecar_api::stocks::StockInfo`. */
export type StockInfo = { id: string; name: string; maker: string; kind: 'black-and-white' | 'colour'; sheet: Sheet };

/** Black and white's film classes (`sidecar_color::spectral::film_sensitivity`): built in, never a stock. */
export const CLASSES = ['panchromatic', 'panchromatic-extended', 'orthochromatic', 'blue-sensitive'];

const models = new Map<string, StockModel | 'loading' | 'missing'>();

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

/** Whether this install has no such stock: an edit made where it was, opened where it isn't. */
export function isMissing(id: string): boolean {
	return models.get(id) === 'missing';
}

/**
 * The stock the edit's black and white names, for the packer, which runs while a slider moves and cannot wait:
 * in hand, or `null` — fetched then, with `ready` called once it lands or is known missing, so the editor
 * draws again. A film class is no stock.
 */
export function stockFor(film: string | undefined, ready: () => void): StockModel | null {
	if (!film || CLASSES.includes(film)) return null;
	const m = models.get(film);
	if (typeof m === 'object') return m;
	if (!m) {
		models.set(film, 'loading');
		fetch(`/api/stocks/${encodeURIComponent(film)}`)
			.then(async (r) => {
				if (!r.ok) throw new Error(`${r.status}`);
				const body: { model?: StockModel | null } = await r.json();
				if (!body.model) throw new Error('not a black-and-white stock');
				models.set(film, body.model);
			})
			.catch(() => models.set(film, 'missing'))
			.finally(ready);
	}
	return null;
}
