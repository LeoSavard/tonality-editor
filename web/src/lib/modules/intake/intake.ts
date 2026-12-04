// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// Uploading a photo from this device (module `intake`, `POST /api/intake`): from the home page's picker, a drop,
// or a photo shared from the phone that the server couldn't find.
import { api } from '$lib/api';
import { keepOriginal } from '$lib/local/originals';

export type FolderItem = { assetKey: string; fileName: string; at: string; bytes: number; modifiedUnix: number; exported: boolean; edited: boolean };
/** What `GET /api/intake/folder` says: where an import can go here, and what the editing folder holds. */
/** `limit`: how many photos the editing folder holds, 0 for no limit. `library`: an Immich library to upload into too. */
export type Folder = { configured: boolean; library: boolean; name?: string; limit?: number; full?: boolean; nextOut?: string | null; items?: FolderItem[] };

export type Destination = 'immich' | 'folder';

/** Where an import can go here: the library when someone is signed in to one, the editing folder when one is configured. */
export function destinations(folder: Folder | null): Destination[] {
	return [...(folder?.library ? (['immich'] as const) : []), ...(folder?.configured ? (['folder'] as const) : [])];
}

/** What this Tonalité can import into; `null` where it can't (the core, or the module with nothing configured). */
export async function loadFolder(): Promise<Folder | null> {
	try {
		const r = await fetch('/api/intake/folder');
		return r.ok && r.headers.get('content-type')?.includes('json') ? await r.json() : null;
	} catch {
		return null;
	}
}

/** Send the photo to `to` and return the asset key the editor opens it by. */
export async function importPhoto(file: File, to: Destination): Promise<string> {
	const q = new URLSearchParams({ to, name: file.name });
	const r = await api(`/api/intake?${q}`, { method: 'POST', headers: { 'content-type': 'application/octet-stream' }, body: file });
	const key: string = (await r.json()).assetKey;
	// On a phone the file stays on the device too, so the editor develops it here rather than downloading the
	// server's proxy (docs/SERVERLESS.md). Lost in the core refactor (eafa43f); raw-parity.mjs is what noticed.
	if (matchMedia('(pointer: coarse)').matches) await keepOriginal(file, key).catch((e) => console.warn('not kept on this device:', e));
	return key;
}
