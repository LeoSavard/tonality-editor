// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// Whether the web is on a phone's layout, as the editor lays itself out (surfaces/EditorSurface.svelte): a screen wider
// than a phone's and tall enough is a computer's (or a tablet's), anything else a phone's, upright or on its side. The
// timeline page's rows go under its picture at the same width (`lg:`). On a phone the web follows the phone app's
// interactions (docs/UI.md, "The owner's calls of 2026-12-17 on History"): a version's actions from its ⋯ or a long
// press, a tap opening it.
import { MediaQuery } from 'svelte/reactivity';

/** A computer's layout, or a tablet's: the editor's side panel beside the photo. */
export const DESKTOP_QUERY = '(min-width: 1024px) and (min-height: 501px)';

const desktop = new MediaQuery(DESKTOP_QUERY, true);

/** On a phone's layout, upright or on its side; read in a component or an effect, it follows the window. */
export const phone = {
	get current(): boolean {
		return !desktop.current;
	}
};
