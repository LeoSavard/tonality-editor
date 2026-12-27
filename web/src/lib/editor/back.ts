// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Where the editor's way back goes: the page that opened the photo when it said so (`?back=`, a path of this app: the
 * photos with `#folders` for a photo chosen in a folder, a clip's page for a frame graded for it, `/videos/<key>`, or a
 * timeline's for one graded for its piece, `/videos/timelines/<id>`), else
 * the photos. With module `video` they are a page of their own (`/photos`), Home being the Photos/Videos chooser, so
 * `photosPage` sends the way back there rather than to the chooser (docs/UX-REVIEW-2.md).
 */
export function backHref(url: URL, photosPage = false): string {
	const back = url.searchParams.get('back');
	if (back && back.startsWith('/') && !back.startsWith('//') && !back.includes('\\')) return back;
	return photosPage ? '/photos' : '/';
}

/** What the way back is called. */
export function backLabel(href: string): string {
	if (href.startsWith('/videos/timelines/')) return 'Back to the timeline';
	if (href.startsWith('/videos/')) return 'Back to the clip';
	if (href.endsWith('#folders')) return 'Back to the folder';
	return href.startsWith('/photos') ? 'Back to the photos' : 'Back to Tonalité';
}

/** The query that carries the way back to another photo's editor: previous and next keep where Back goes. */
export function backQuery(url: URL): string {
	const back = url.searchParams.get('back');
	return back ? `?back=${encodeURIComponent(back)}` : '';
}
