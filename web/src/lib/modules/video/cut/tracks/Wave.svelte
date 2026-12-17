<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A clip's sound from `start` to `end` seconds of it, drawn about a middle line as the phone draws it (`TimelineTracks.swift`,
`waveform`): a bar every two pixels, as tall as the loudest sample there; a flat line where it is quiet or not read
yet. The strip is `width` wide; only the part of it in view (`from` to `to`) is drawn, so a long clip zoomed in costs
no more than a short one. -->
<script lang="ts">
	import { bars } from './layout';
	import type { Peaks } from './waves';

	let { peaks, start, end, width, height, from, to }: { peaks: Peaks | null; start: number; end: number; width: number; height: number; from: number; to: number } = $props();

	let canvas = $state<HTMLCanvasElement>();
	/** The part drawn, on whole bars. */
	const left = $derived(Math.max(0, Math.floor(from / 2) * 2));
	const seen = $derived(Math.max(0, Math.min(width, to) - left));

	$effect(() => {
		const c = canvas;
		if (!c) return;
		const scale = Math.min(globalThis.devicePixelRatio || 1, 2);
		c.width = Math.max(1, Math.round(seen * scale));
		c.height = Math.max(1, Math.round(height * scale));
		const g = c.getContext('2d');
		if (!g) return;
		const style = getComputedStyle(c);
		g.setTransform(scale, 0, 0, scale, 0, 0);
		g.clearRect(0, 0, seen, height);
		const mid = height / 2;
		g.fillStyle = style.getPropertyValue('--color-line');
		g.fillRect(0, mid - 0.5, seen, 1);
		if (!peaks || peaks.peaks.length === 0) return;
		g.fillStyle = style.getPropertyValue('--color-fg-2');
		g.globalAlpha = 0.8;
		bars(peaks.peaks, peaks.rate, start, end, width, left, left + seen).forEach((peak, n) => {
			const h = Math.max(1, peak * (height - 4));
			g.fillRect(n * 2, mid - h / 2, 1.5, h);
		});
		g.globalAlpha = 1;
	});
</script>

<canvas bind:this={canvas} class="pointer-events-none absolute top-0" style="left: {left}px; width: {seen}px; height: {height}px" aria-hidden="true"></canvas>
