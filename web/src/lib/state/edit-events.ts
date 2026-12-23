// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * What the photo editor does when the event stream says a photo's edit changed (`tonality_api::events::edit`;
 * docs/DEVICES.md, "The event stream"): the decision alone, with no state of its own, so it can be tested as it is.
 */

/** An `edit` event: photo `key` (the full key the route names, a virtual copy's included) is at history head `head`,
 *  its edit `etag`, since `at` (milliseconds since 1970). */
export type EditChanged = { key: string; head: string; etag: string; at?: number };

/** What the editor holds of the open photo, as far as the decision needs. */
export type Standing = {
	/** The key the photo was opened as: the same form the event names. */
	key: string;
	/** The history node the edit on screen came from. */
	head: string;
	/** Changes not yet saved. */
	dirty: boolean;
	/** A save, or a version operation of this editor's own (a version opened, the later ones deleted), is out. */
	saving: boolean;
};

/**
 * `reload`: the server holds a version this editor doesn't show and nothing here would be lost: read the edit again.
 * `behind`: another device saved, but this one has unsaved changes: nothing now; the next save's three-way merge puts
 * both together (or keeps both, a fork), and the save's answer says which. `none`: not this photo, this editor's own
 * save (the head it already shows, or one it is saving towards: the save's answer tells what happened), or an
 * event of the open photo already shown.
 */
export function reaction(e: EditChanged | null, s: Standing): 'reload' | 'behind' | 'none' {
	// The server can't say what was missed: read again where it costs nothing.
	if (e === null) return s.dirty || s.saving ? 'none' : 'reload';
	if (e.key !== s.key) return 'none';
	if (e.head === s.head) return 'none';
	if (s.saving) return 'none';
	return s.dirty ? 'behind' : 'reload';
}
