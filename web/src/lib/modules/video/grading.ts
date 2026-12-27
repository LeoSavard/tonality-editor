// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * A grade made in the photo editor on a frame of a clip (module `video`; docs/VIDEO.md, "A clip's grade"; the owner,
 * 2026-12-26: "rather than save the frame that's been edited, just save the settings that made the grade"). The grade
 * is the settings, kept on the clip in the library or on a timeline's piece; the frame is only a picture to grade on.
 *
 * Grading opens the frame under the playhead in the photo editor, its edit made by the server to start at the grade
 * as it stands (`makeStill`), so the editor's history begins at that grade and every change after it is a step of
 * its own. The page that sent the person there takes the frame's edit back as the grade when it is shown again,
 * however they come back (the editor's way back, the browser's, a reload): where the edit was changed from where it
 * started (its ETag moved), it is the clip's or the piece's grade from then on; where it wasn't, nothing is written.
 * What waits to come back is kept for the tab (`sessionStorage`), one for each clip or piece.
 */
import type { EditParams } from '$lib/types';
import { makeStill } from './video';

/** A frame being graded: the photo it is, the ETag its edit started at, and where in the film it is. */
export type Grading = { still: string; etag: string; at: number };

const STORE = 'tonality.video.grading';

/** What a grade is for: a clip in the library, or a timeline's piece (a storyline clip, a video on a lane). */
export const forClip = (key: string) => `clip:${key}`;
export const forPiece = (timeline: string, piece: string) => `piece:${timeline}:${piece}`;

function all(): Record<string, Grading> {
	try {
		return JSON.parse(sessionStorage.getItem(STORE) ?? '{}') as Record<string, Grading>;
	} catch {
		return {};
	}
}
function keep(list: Record<string, Grading>) {
	try {
		sessionStorage.setItem(STORE, JSON.stringify(list));
	} catch {
		/* No storage (a private window that refuses it): the grade comes back only by the way back's page load. */
	}
}

/** The frame at `at` seconds of clip `key` made ready to grade for `target`, starting at the grade as it stands
 *  (`from`: a timeline piece's, its own or its clip's; left out, the clip's own); the photo's key, to open. */
export async function begin(target: string, key: string, at: number, from?: { grade: EditParams | Record<string, unknown> | null; piece: string }): Promise<string> {
	const made = await makeStill(key, at, from);
	const r = await fetch(`/api/assets/${made.assetKey}/edit`);
	if (!r.ok) throw new Error(`The frame to grade can’t be opened (${r.status}).`);
	const { etag } = (await r.json()) as { etag: string };
	keep({ ...all(), [target]: { still: made.assetKey, etag, at } });
	return made.assetKey;
}

/** The gradings waiting to come back whose target starts with `prefix`, by target. */
export function waiting(prefix: string): [string, Grading][] {
	return Object.entries(all()).filter(([t]) => t.startsWith(prefix));
}

/** The grade a frame being graded hands back, and it is let go: its edit where the person changed it, `undefined`
 *  where they didn't (or it can't be read any more). */
export async function takeBack(target: string, g: Grading): Promise<EditParams | undefined> {
	const list = all();
	delete list[target];
	keep(list);
	try {
		const r = await fetch(`/api/assets/${g.still}/edit`);
		if (!r.ok) return undefined;
		const { edit, etag } = (await r.json()) as { edit: EditParams; etag: string };
		return etag === g.etag ? undefined : edit;
	} catch {
		return undefined;
	}
}
