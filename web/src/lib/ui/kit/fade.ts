// SPDX-License-Identifier: Apache-2.0
// Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
// A row that scrolls rather than squeezes says where more is hidden (docs/STYLE.md, "Components"): `data-more` on the
// row is "start", "end" or "both", and layout.css fades that edge. Use as `{@attach fade}` on the scrolling element, with
// `data-fade="vertical"` on a column.

/** Which edges hide something, for a row scrolled to `pos` of `size` in a box `view` long (1 px of slack). */
export function hiddenEdges(pos: number, size: number, view: number): 'start' | 'end' | 'both' | null {
	const start = pos > 1;
	const end = pos + view < size - 1;
	return start && end ? 'both' : start ? 'start' : end ? 'end' : null;
}

export function fade(el: HTMLElement): () => void {
	const vertical = el.dataset.fade === 'vertical';
	const update = () => {
		const more = vertical ? hiddenEdges(el.scrollTop, el.scrollHeight, el.clientHeight) : hiddenEdges(el.scrollLeft, el.scrollWidth, el.clientWidth);
		if (more) el.dataset.more = more;
		else delete el.dataset.more;
	};
	update();
	el.addEventListener('scroll', update, { passive: true });
	const ro = new ResizeObserver(update);
	ro.observe(el);
	for (const child of el.children) ro.observe(child);
	return () => {
		el.removeEventListener('scroll', update);
		ro.disconnect();
	};
}
