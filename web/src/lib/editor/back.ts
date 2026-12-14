// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
/**
 * Where the editor's way back goes: Home, or the page that opened the photo when it said so (`?back=`, a path of this
 * app: a clip's page opens its grade's still with `?back=/videos/<key>`, module `video`).
 */
export function backHref(url: URL): string {
	const back = url.searchParams.get('back');
	return back && back.startsWith('/') && !back.startsWith('//') && !back.includes('\\') ? back : '/';
}

/** What the way back is called. */
export function backLabel(href: string): string {
	return href.startsWith('/videos/') ? 'Back to the clip' : 'Back to Tonalité';
}
