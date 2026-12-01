// SPDX-License-Identifier: Apache-2.0
// Work on the photo that the person may be waiting for — the server developing a preview, a proxy or a loupe tile,
// the models' masks, a long GPU pass — counted while it runs, so the photo can say "processing" once something has
// taken longer than `DELAY_MS` (the owner, 2026-12-01). Anything quicker never shows: a slider's frames don't flicker it.

/** How long work runs before the photo says so. */
export const DELAY_MS = 500;

let running = $state(0);
let shown = $state(false);
let timer: ReturnType<typeof setTimeout> | undefined;

function begin() {
	running += 1;
	if (running === 1) timer = setTimeout(() => (shown = running > 0), DELAY_MS);
}

function end() {
	running = Math.max(0, running - 1);
	if (running === 0) {
		clearTimeout(timer);
		shown = false;
	}
}

/** Counts `work` as running until it settles, and returns it unchanged. */
export function track<T>(work: Promise<T>): Promise<T> {
	begin();
	return work.finally(end);
}

/** The requests that are work on a photo, as opposed to saving, listing or settings. */
const PHOTO_WORK = /^\/api\/assets\/[^/]+\/(preview|proxy|masks|loupe|tile|depth|camera|focus)\b/;

export function isPhotoWork(path: string): boolean {
	return PHOTO_WORK.test(path);
}

export const activity = {
	/** True once some work has run for longer than `DELAY_MS`, until all of it has finished. */
	get shown() {
		return shown;
	},
	get running() {
		return running;
	}
};
