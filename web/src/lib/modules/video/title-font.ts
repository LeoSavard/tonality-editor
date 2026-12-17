// SPDX-License-Identifier: Apache-2.0
// Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
// The titles' typeface (docs/UI.md, "Titles"; the owner, 2026-12-17: one open font on every device): Inter Display,
// Regular and Bold, the same files the server's export and the phone draw titles with (`assets/fonts/`, OFL-1.1, its
// licence beside them), loaded once when a title is first shown.
import regular from '../../../../../assets/fonts/InterDisplay-Regular.ttf?url';
import bold from '../../../../../assets/fonts/InterDisplay-Bold.ttf?url';

/** The family titles are drawn in, falling back to the page's sans serif while it loads. */
export const TITLE_FONT = "'Inter Display', system-ui, sans-serif";

let loading: Promise<void> | null = null;

/** Load the two faces into the page (once); a failure leaves titles in the fallback. */
export function loadTitleFont(): Promise<void> {
	if (loading) return loading;
	if (typeof FontFace === 'undefined' || typeof document === 'undefined') return (loading = Promise.resolve());
	const faces = [new FontFace('Inter Display', `url(${regular})`, { weight: '400' }), new FontFace('Inter Display', `url(${bold})`, { weight: '700' })];
	loading = Promise.all(faces.map((f) => f.load().then((loaded) => document.fonts.add(loaded))))
		.then(() => undefined)
		.catch(() => undefined);
	return loading;
}
