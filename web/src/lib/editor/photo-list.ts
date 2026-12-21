// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The photos a photo was opened from — a folder's files, Recent, the imported photos — so the editor can step to the
// previous and next one (docs/UX-REVIEW-2.md, "Switch to the next or previous photo"). The page that opens the photo
// keeps the list for this tab as it was shown: Recent reorders itself as each photo is opened, so the editor can't
// fetch it again and find the same neighbours. Pure but for the storage, so it is tested without a page.

/** One photo of the list: its key once known; a folder's files are opened by name, so they have none until then. */
export type ListedPhoto = { name: string; key?: string };

export type PhotoList = {
	items: ListedPhoto[];
	/** The folder the names are in (`/api/folders/<root>/list?dir=`): a photo without its key is opened from it. */
	folder?: { root: number; dir: string };
};

const KEY = 'tonality.photoList';

/** Keep the list a photo is being opened from, for this tab. */
export function keepList(list: PhotoList): void {
	try {
		sessionStorage.setItem(KEY, JSON.stringify(list));
	} catch {
		// No storage: the editor has no previous and next, as for a photo opened from a link.
	}
}

/** The list kept by the page that opened the photo, if any. */
export function keptList(): PhotoList | null {
	try {
		const v = JSON.parse(sessionStorage.getItem(KEY) ?? 'null');
		return v && Array.isArray(v.items) ? v : null;
	} catch {
		return null;
	}
}

/**
 * Where the photo open is in the list: by its key (the edit's, or the photo's under a virtual copy), or in a folder by
 * its file name; -1 when it isn't in it, as for a photo opened from a link after browsing elsewhere.
 */
export function placeIn(list: PhotoList, keys: string[], name?: string): number {
	const byKey = list.items.findIndex((p) => p.key !== undefined && keys.includes(p.key));
	if (byKey >= 0 || !list.folder || !name) return byKey;
	return list.items.findIndex((p) => p.name === name && p.key === undefined);
}

/** The path of a listed photo in its folder, as `/api/folders/<root>/open` takes it. */
export const pathIn = (folder: { dir: string }, name: string): string => (folder.dir ? `${folder.dir}/${name}` : name);
