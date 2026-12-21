// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Which copy of a clip's preview a browser plays (module `video`; docs/VIDEO.md, "Immich's copies"). Where Immich
 * has encoded a film, its encode is the preview; a browser that doesn't decode its picture (Chromium without H.264
 * or HEVC, on Linux) plays its sound alone and reports nothing, so the page looks at what came (`soundOnly`) and
 * plays the server's own preview in its place (`otherCopy`), from the start once that has been found
 * (`wantsOwnPreviews`). Plain functions, tested by `npm test` (scripts/copies.test.mjs).
 */
import type { Proxy } from './video';

/** Whether a preview is the server's own, asked for by name. */
export const ownPreview = (p: Proxy | null | undefined): boolean => p?.state === 'ready' && !!p.own;

/** Whether a film has come with no picture: a browser given a film whose picture it can't decode and whose sound
 *  it can (Chromium without H.264 or HEVC, given Immich's encode) plays the sound alone and reports no error; its
 *  time moves, it seeks at once, and no frame is ever shown. Told once it has data: its picture's size is nothing.
 *  `sized`: asked as the film says its size is known (`loadedmetadata`), by a page that loads no more of a film
 *  than that until it plays. */
export const soundOnly = (el: { readyState: number; videoWidth: number; videoHeight: number }, sized = false): boolean => (sized ? el.readyState >= 1 : el.readyState >= 2) && el.videoWidth === 0 && el.videoHeight === 0;

/** What to do about a clip's preview this browser can't show (`soundOnly`, or the film failing): play the copy the
 *  server keeps where the one on the device was tried (`server`), ask for the server's own where Immich's encode
 *  was (`own`), and where that is the server's own already, say so (`none`). */
export function otherCopy(p: Proxy | null | undefined, fromDevice: boolean): 'server' | 'own' | 'none' {
	if (p?.state === 'ready' && p.upright && !p.own) return 'own';
	return fromDevice ? 'server' : 'none';
}

const OWN_PREVIEWS = 'tonality.previews.own';
/** Whether this browser was found to show no picture of Immich's encodes (`soundOnly`): the server's own previews
 *  are asked for from the start, here, from then on. */
export function wantsOwnPreviews(): boolean {
	try {
		return localStorage.getItem(OWN_PREVIEWS) === '1';
	} catch {
		return false;
	}
}
/** It was found so (`wantsOwnPreviews`): kept, for this browser. */
export function keepOwnPreviews() {
	try {
		localStorage.setItem(OWN_PREVIEWS, '1');
	} catch {
		/* Not kept: found again at the next visit. */
	}
}
