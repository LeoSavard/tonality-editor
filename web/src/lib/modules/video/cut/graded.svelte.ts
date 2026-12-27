// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * The clips' graded previews (module `video`; docs/VIDEO.md, "Graded previews"), which a viewer plays in place of
 * their ungraded previews so a graded clip plays graded (the owner, 2026-12-21, from the phone: docs/PEER.md P-34). The
 * server makes each (`POST /api/video/clips/{key}/graded`): the proxy's size, every frame through the clip's grade as
 * its render develops it, turned, steadied and cropped as its frames through the edit are. Each is asked for once per
 * edit that makes it, and watched until it is ready; until then, and where it can't be had, the ungraded preview
 * plays, its stills graded. Asked only of a browser that plays AV1, as they are encoded.
 */
import type { EditParams } from '$lib/types';
import { version, type ClipEdit } from '../video';

/** Where a graded preview stands: as a preview's, with its name once the server has given one. */
export type GradedState =
	| { state: 'queued' | 'making'; version: string; progress?: number }
	| { state: 'ready'; version: string }
	| { state: 'failed' | 'none'; version?: string; reason?: string };

/** What makes a graded preview, as the page names it: its clip's edit without what the player applies itself (its
 *  in and out, level and mute), and the grade it is played with (a piece's own, a storyline clip's or a lane video's,
 *  or the clip's). */
export function gradedId(key: string, edit: ClipEdit, grade: EditParams | Record<string, unknown> | null): string {
	return `${key}|${version({ ...edit, inS: 0, outS: null, volumeDb: 0, muted: false, gradeFrom: null, still: null, grade: (grade ?? null) as EditParams | null })}`;
}

/** Whether a clip's edit asks for a graded preview: it grades or steadies. An identity grade asks, and the server,
 *  which decides what is identity (`tonality_video::edit::is_identity_grade`), answers it has none. */
export const wantsGraded = (edit: ClipEdit | undefined, grade: unknown): boolean => !!edit && (!!grade || !!edit.steady);

/** Whether this browser plays the graded previews' AV1 (10-bit, in MP4). */
function playsAv1(): boolean {
	if (typeof document === 'undefined') return false;
	try {
		return document.createElement('video').canPlayType('video/mp4; codecs="av01.0.05M.10"') !== '';
	} catch {
		return false;
	}
}

export class GradedPreviews {
	/** By `gradedId`. */
	states = $state<Record<string, GradedState>>({});
	private timers = new Map<string, ReturnType<typeof setTimeout>>();
	private closed = false;
	/** This browser can play them at all; else nothing is asked for. */
	readonly offered = playsAv1();

	/** The graded preview of `key` through `edit` with `grade` (a piece's own, `item`, else the clip's), asked for if it
	 *  hasn't been. Not from a page's drawing: it changes what is known. */
	ensure(key: string, edit: ClipEdit, grade: EditParams | Record<string, unknown> | null, item: boolean) {
		if (!this.offered || !wantsGraded(edit, grade)) return;
		const id = gradedId(key, edit, grade);
		if (this.states[id]) return;
		this.states[id] = { state: 'queued', version: '' };
		this.ask(id, key, item ? grade : null);
	}

	/** Its address once it is ready (`ensure`), else `undefined`. */
	url(key: string, edit: ClipEdit, grade: EditParams | Record<string, unknown> | null): string | undefined {
		if (!this.offered || !wantsGraded(edit, grade)) return undefined;
		const s = this.states[gradedId(key, edit, grade)];
		return s?.state === 'ready' ? `/api/video/clips/${key}/graded/${s.version}.mp4` : undefined;
	}

	/** A graded preview that couldn't be played: the ungraded one plays from then on. */
	refuse(src: string) {
		for (const [id, s] of Object.entries(this.states)) if (s.state === 'ready' && src.includes(`/graded/${s.version}.mp4`)) this.states[id] = { state: 'failed', reason: 'not played here' };
	}

	private async ask(id: string, key: string, grade: EditParams | Record<string, unknown> | null) {
		if (this.closed) return;
		let next: GradedState;
		try {
			const r = await fetch(`/api/video/clips/${key}/graded`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(grade ? { grade } : {}) });
			next = r.ok ? ((await r.json()) as GradedState) : { state: 'failed', reason: `${r.status}` };
		} catch (e) {
			next = { state: 'failed', reason: e instanceof Error ? e.message : String(e) };
		}
		if (this.closed) return;
		this.states[id] = next;
		if (next.state === 'queued' || next.state === 'making') this.timers.set(id, setTimeout(() => this.ask(id, key, grade), 1500));
	}

	close() {
		this.closed = true;
		for (const t of this.timers.values()) clearTimeout(t);
		this.timers.clear();
	}
}
