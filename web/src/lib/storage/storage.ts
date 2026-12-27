// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Where what is sent to this server is filed (Settings → Storage; `crates/api/src/storage.rs`, docs/UI.md "Storage"):
// the settings as `GET /api/settings/storage` answers them, saved with `PUT`, and the example a scheme gives as it is
// written (`POST /api/settings/storage/example`). The server renders every example; the page never renders a template.

export type Kind = 'photos' | 'clips' | 'takes' | 'imports';

/** A kind's folder, scheme and months' language: `tonality_api::storage::Scheme`. */
export type Scheme = { folder: string; template: string; monthLocale: string };

/** One kind as the page reads it: `storage::Where`, with what the page adds. */
export type Stored = {
	kind: Kind;
	label: string;
	/** Empty for a kind this server could take but has no folder for yet. */
	folder: string;
	template: string | null;
	monthLocale: string | null;
	path: string | null;
	example: string;
	/** Immich decides where it goes: shown, not changed here. */
	immich: boolean;
	/** Saved here, over the configuration's. */
	setHere: boolean;
	configured: Scheme | null;
	/** The folders it may go to; `own` is the scheme of one Immich files itself. */
	folders: { name: string; immich: boolean; own: Scheme | null }[];
	presets: { name: string; template: string; path: string | null; example: string | null }[];
};

export type StorageSettings = {
	revision: number;
	day: string;
	kinds: Stored[];
	languages: { code: string; name: string }[];
	mayChange: boolean;
	/** Who may change them, in a sentence, for those who may not. */
	who: string;
};

async function answer<T>(r: Response): Promise<T> {
	if (!r.ok) throw new Error((await r.text()) || r.statusText);
	return r.json();
}

/** The settings, or `null` where this server has none (no module that files what is sent). */
export async function load(): Promise<StorageSettings | null> {
	const r = await fetch('/api/settings/storage');
	if (r.status === 404) return null;
	return answer(r);
}

/** The kinds named set (`null`: back to the configuration's): answered as `load`. Refused with the server's sentence. */
export async function save(kinds: Partial<Record<Kind, Scheme | null>>): Promise<StorageSettings> {
	return answer(
		await fetch('/api/settings/storage', {
			method: 'PUT',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ kinds })
		})
	);
}

/** Where `kind` would go by `scheme` today: its example, or why it can't be saved (thrown, as a sentence). */
export async function example(kind: Kind, scheme: Scheme, signal?: AbortSignal): Promise<{ path: string | null; example: string | null }> {
	return answer(
		await fetch('/api/settings/storage/example', {
			method: 'POST',
			headers: { 'content-type': 'application/json' },
			body: JSON.stringify({ kind, ...scheme }),
			signal
		})
	);
}

/** Whether a template names a month by its name, so the language matters. */
export const namesMonths = (template: string) => /\{\{MMMM?\}\}/.test(template);
