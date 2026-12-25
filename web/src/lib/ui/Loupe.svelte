<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Detail tile rendered by the server from the full-resolution image, with denoise and sharpening applied — effects
that can't be judged on a downsampled proxy. Refreshes 250 ms after the last change. At 100 % one image pixel is
one screen pixel; at 150 % and 200 % the server renders a smaller tile and it is shown enlarged, pixel for pixel,
so what is judged is still the full-resolution render. A double tap (or double click) steps through the three; the
buttons pick one. -->
<script lang="ts">
	import type { DisplaySpace, EditParams } from '$lib/types';
	import { track } from '$lib/activity.svelte';

	/** `square` on the photo, where it is a corner of it; a 2:1 strip on a phone's tool sheet otherwise. */
	type Props = { assetKey: string; edit: EditParams; center: [number, number]; colorSpace: DisplaySpace; square?: boolean };
	let { assetKey, edit, center, colorSpace, square = false }: Props = $props();

	const SCALES = [1, 1.5, 2] as const;
	type Scale = (typeof SCALES)[number];
	const STORED = 'tonality.loupeScale';
	const stored = (): Scale => {
		try {
			const v = Number(localStorage.getItem(STORED));
			return (SCALES as readonly number[]).includes(v) ? (v as Scale) : 1;
		} catch {
			return 1;
		}
	};
	let scale = $state<Scale>(stored());

	let box: HTMLDivElement;
	let url = $state<string | null>(null);
	let loading = $state(false);
	let error = $state('');
	let seq = 0;
	/**
	 * One tile asked for at a time: a change while one is made waits for it, and only the latest is asked for then. On a
	 * slow server, a tile per change piled up past the six requests a browser makes to one server at once, and the
	 * edit's saves waited behind them.
	 */
	let asking = false;
	let next: string | null = null;

	$effect(() => {
		const body = JSON.stringify({ center, size: [0, 0], edit, colorSpace, scale });
		const timer = setTimeout(() => refresh(body), 250);
		return () => clearTimeout(timer);
	});

	function setScale(next: Scale) {
		scale = next;
		try {
			localStorage.setItem(STORED, String(next));
		} catch {
			// A private window: the choice lasts as long as the page.
		}
	}

	// A double tap or double click steps 100 → 150 → 200 → 100 %. Told from pointer events, which a phone sends for
	// taps and a desktop for clicks alike; the page's touch-action keeps a phone from zooming itself instead.
	let lastTap = { t: 0, x: 0, y: 0 };
	function tapped(e: PointerEvent) {
		const now = performance.now();
		if (now - lastTap.t < 320 && Math.hypot(e.clientX - lastTap.x, e.clientY - lastTap.y) < 24) {
			setScale(SCALES[(SCALES.indexOf(scale) + 1) % SCALES.length]);
			lastTap = { t: 0, x: 0, y: 0 };
		} else lastTap = { t: now, x: e.clientX, y: e.clientY };
	}

	async function refresh(json: string) {
		if (asking) {
			next = json;
			return;
		}
		asking = true;
		const mine = ++seq;
		const body = JSON.parse(json);
		// The tile in image pixels: the box's device pixels at 100 %, fewer when it is to be shown enlarged.
		const px = Math.min(1024, Math.round(((box?.clientWidth ?? 320) * devicePixelRatio) / body.scale));
		body.size = [px, px];
		delete body.scale;
		loading = true;
		try {
			const r = await track(fetch(`/api/assets/${assetKey}/loupe`, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) }), 'Developing the loupe');
			if (!r.ok) throw new Error(await r.text());
			const blob = await r.blob();
			if (mine !== seq) return;
			if (url) URL.revokeObjectURL(url);
			url = URL.createObjectURL(blob);
			error = '';
		} catch (e) {
			if (mine === seq) error = e instanceof Error ? e.message : String(e);
		} finally {
			asking = false;
			if (next !== null) {
				const latest = next;
				next = null;
				refresh(latest);
			} else if (mine === seq) loading = false;
		}
	}
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<!-- Square where there is room; a 2:1 strip on a phone, where a square as wide as the screen would fill the tool
     sheet on its own (the owner, 2026-11-19). -->
<div bind:this={box} class="relative w-full touch-manipulation overflow-hidden rounded-card bg-ground select-none {square ? 'aspect-square' : 'aspect-[2/1] sm:aspect-square'}" onpointerup={tapped}>
	{#if url}<img src={url} alt="Detail at {scale * 100} %" class="h-full w-full bg-[repeating-conic-gradient(rgb(115_115_115)_0_25%,rgb(153_153_153)_0_50%)] bg-size-[16px_16px] object-cover [image-rendering:pixelated]" draggable="false" />{/if}
	<!-- The scale is one button in the corner, 100 → 150 → 200 % in turn, so the detail itself stays in view (the owner,
	     2026-12-01: three buttons covered a phone's loupe whole). -->
	<div class="absolute bottom-1 left-1 flex items-center gap-1 text-xs">
		<button
			type="button"
			class="inline-flex min-h-control min-w-14 items-center justify-center rounded-control bg-ground/55 px-2 text-fg tabular-nums backdrop-blur-sm"
			title="Show the detail at {SCALES[(SCALES.indexOf(scale) + 1) % SCALES.length] * 100} % (or double tap the loupe)"
			aria-label="Loupe scale {scale * 100} %: change"
			onpointerup={(e) => e.stopPropagation()}
			onclick={() => setScale(SCALES[(SCALES.indexOf(scale) + 1) % SCALES.length])}>{scale * 100} %</button
		>
		{#if loading}<span class="rounded-control bg-ground/55 px-1.5 py-0.5 text-fg-2 backdrop-blur-sm">rendering…</span>{/if}
	</div>
	{#if error}<p class="absolute inset-x-2 top-2 text-xs text-danger">{error}</p>{/if}
	{#if !url && !error}<p class="pointer-events-none absolute inset-0 grid place-items-center text-xs text-muted">Rendering detail…</p>{/if}
</div>
