// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// What the status line under the photo's name says about saving (docs/UX-PLAN.md, "Saving: every case"). Edits save
// themselves; this is the one place that says how that is going, as text, never as a disabled button. Pure, so every
// case is tested (save-status.test.mjs).

export type WriteAccess = 'ok' | 'read-only' | 'denied';

export type SaveFacts = {
	/** Edited by a newer Tonalité: shown, not changed. */
	readOnly: boolean;
	write: WriteAccess;
	/** Changes not yet in the sidecar. */
	dirty: boolean;
	saving: boolean;
	/** The last save failed, and why; cleared by the next one that works. */
	failed: string | null;
	/** Seconds until the next try after a failure, when one is planned. */
	retryIn?: number | null;
	/** No network, as the browser knows it. */
	offline?: boolean;
};

export type SaveKind = 'saved' | 'saving' | 'unsaved' | 'device' | 'failed' | 'read-only';

export type SaveStatus = {
	kind: SaveKind;
	/** The line itself, short enough for a phone's top bar. */
	text: string;
	/** Said by a screen reader and shown on a long press or hover: the whole reason. */
	detail: string;
	/** Tapping the line does something: save now, or try again. */
	action: 'save' | 'retry' | null;
};

export function saveStatus(f: SaveFacts): SaveStatus {
	if (f.readOnly) return { kind: 'read-only', text: 'Read-only', detail: 'This photo was edited with a newer Tonalité. Update Tonalité to change it.', action: null };
	if (f.write !== 'ok') {
		const why = f.write === 'read-only' ? 'This folder is mounted read-only' : "Tonalité's account may not write in this folder";
		return {
			kind: 'device',
			text: f.dirty ? 'Kept on this device' : 'Not saved here',
			detail: `${why}, so edits stay on this device as a draft. Export still works.`,
			action: null
		};
	}
	if (f.saving) return { kind: 'saving', text: 'Saving…', detail: 'Saving the edit beside the photo.', action: null };
	if (f.failed && f.dirty) {
		const when = f.offline ? 'when the network is back' : f.retryIn ? `again in ${f.retryIn} s` : '';
		return {
			kind: 'failed',
			text: "Couldn't save",
			detail: `The last save failed (${f.failed}). The edit is kept on this device${when ? `, and Tonalité tries ${when}` : ''}. Tap to try now.`,
			action: 'retry'
		};
	}
	if (f.dirty) return { kind: 'unsaved', text: 'Unsaved', detail: 'Saved by itself a few seconds after the last change. Tap to save now.', action: 'save' };
	return { kind: 'saved', text: 'Saved', detail: 'The edit is saved beside the photo; the photo itself is never changed.', action: null };
}

/** How long to wait before trying a failed save again: 2, 4, 8… seconds, at most a minute. */
export const retryDelay = (attempt: number): number => Math.min(60, 2 ** Math.max(1, attempt));

/**
 * Whether a save may use `keepalive` (the one sent as the page is closing): browsers refuse a keepalive request
 * whose body is over 64 KiB, so a larger edit goes as an ordinary request, which usually still finishes, and the
 * device's draft holds it either way.
 */
export const KEEPALIVE_LIMIT = 60 * 1024;
export const mayKeepAlive = (bodyBytes: number): boolean => bodyBytes < KEEPALIVE_LIMIT;
