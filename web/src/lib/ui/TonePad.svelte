<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The tone rendering pad (docs/research/colour-system.md): one square, two whole-number axes 0…100 — X where the curves
act (each pixel's brightness, colour ratios kept → red, green and blue apart, hue held), Y where bright colours go
(keep their colour → toward white). A finger or a pointer drags the marker; every step re-renders the photo, and
letting go is one change in History. Arrow keys move it by 1, with Shift by 10. -->
<script lang="ts">
	import type { Snippet } from 'svelte';

	type Props = {
		x: number;
		y: number;
		/** Every step while dragging: re-render. */
		onchange: (x: number, y: number) => void;
		/** Let go, or a key or a typed value: one change. */
		oncommit: () => void;
		/** Fill the height it is given (the phone's tool sheet), square, rather than the width. */
		fill?: boolean;
		disabled?: boolean;
		/** Something for the pad's top-right corner (the ⓘ), out of the drag's way. */
		corner?: Snippet;
		/** What goes with the fields (Out-of-gamut colour): beside the pad when it fills a phone's sheet, under it otherwise. */
		aside?: Snippet;
	};
	let { x, y, onchange, oncommit, fill = false, disabled = false, corner, aside }: Props = $props();

	let pad: HTMLDivElement;
	let dragging = false;
	const clamp = (v: number) => Math.min(100, Math.max(0, Math.round(v)));

	function at(e: PointerEvent): [number, number] {
		const r = pad.getBoundingClientRect();
		return [clamp(((e.clientX - r.left) / r.width) * 100), clamp((1 - (e.clientY - r.top) / r.height) * 100)];
	}
	function set(nx: number, ny: number) {
		if (nx !== x || ny !== y) onchange(nx, ny);
	}
	function down(e: PointerEvent) {
		if (disabled) return;
		pad.setPointerCapture(e.pointerId);
		dragging = true;
		set(...at(e));
	}
	function move(e: PointerEvent) {
		if (dragging) set(...at(e));
	}
	function up() {
		if (!dragging) return;
		dragging = false;
		oncommit();
	}
	function key(e: KeyboardEvent) {
		if (disabled) return;
		const step = e.shiftKey ? 10 : 1;
		const d: Record<string, [number, number]> = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, step], ArrowDown: [0, -step] };
		if (e.key === 'Home') {
			e.preventDefault();
			set(0, 0);
			oncommit();
			return;
		}
		const dd = d[e.key];
		if (!dd) return;
		e.preventDefault();
		set(clamp(x + dd[0]), clamp(y + dd[1]));
		oncommit();
	}
	function typed(axis: 'x' | 'y', v: string) {
		const n = Number(v);
		if (!Number.isFinite(n)) return;
		if (axis === 'x') set(clamp(n), y);
		else set(x, clamp(n));
		oncommit();
	}
	const lines = Array.from({ length: 9 }, (_, i) => (i + 1) * 10);
</script>

{#snippet fields()}
	<label class="flex items-center gap-1.5">
		<span>{fill ? 'X' : 'X, where the curves act'}</span>
		<input type="number" min="0" max="100" step="1" value={x} {disabled} class="h-control w-16 rounded-control border border-line bg-raised px-2 text-base text-fg tabular-nums pointer-fine:text-xs" onchange={(e) => typed('x', e.currentTarget.value)} />
	</label>
	<label class="flex items-center gap-1.5">
		<span>{fill ? 'Y' : 'Y, toward white'}</span>
		<input type="number" min="0" max="100" step="1" value={y} {disabled} class="h-control w-16 rounded-control border border-line bg-raised px-2 text-base text-fg tabular-nums pointer-fine:text-xs" onchange={(e) => typed('y', e.currentTarget.value)} />
	</label>
{/snippet}

<!-- On a phone (the owner, 2026-12-01): the pad as large as the sheet allows, X and Y stacked beside it, and what goes
     with them (Out-of-gamut colour) under both. The row measures itself (a size container), and the pad's side is the
     smaller of its height and its width less the fields' column, so the pad never covers them, in any browser. -->
<div class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-3 {fill ? 'h-full min-h-0 grid-rows-[minmax(0,1fr)_auto]' : ''}">
	<div class={fill ? 'flex min-h-0 min-w-0 items-start gap-3 [container-type:size]' : 'grid place-items-center'}>
		<div
			bind:this={pad}
			class="relative aspect-square shrink-0 touch-none rounded-card bg-ground outline-none select-none focus-visible:ring-2 focus-visible:ring-pick {fill ? '' : 'w-full'} {disabled ? 'opacity-50' : 'cursor-crosshair'}"
			style:width={fill ? 'min(100cqh, calc(100cqw - 5.75rem))' : undefined}
			role="slider"
			tabindex={disabled ? -1 : 0}
			aria-label="Tone rendering: X where the curves act, Y where bright colours go"
			aria-valuemin={0}
			aria-valuemax={100}
			aria-valuenow={x}
			aria-valuetext="X {x}, Y {y}"
			aria-disabled={disabled}
			onpointerdown={down}
			onpointermove={move}
			onpointerup={up}
			onpointercancel={up}
			onkeydown={key}
		>
			<svg viewBox="0 0 100 100" class="absolute inset-0 size-full" aria-hidden="true">
				{#each lines as v (v)}
					<line x1={v} x2={v} y1="0" y2="100" stroke="currentColor" class="text-line" stroke-width={v === 50 ? 0.35 : 0.2} vector-effect="non-scaling-stroke" />
					<line y1={v} y2={v} x1="0" x2="100" stroke="currentColor" class="text-line" stroke-width={v === 50 ? 0.35 : 0.2} vector-effect="non-scaling-stroke" />
				{/each}
				<!-- Where a new photo starts (`NEW_PER_CHANNEL`, `NEW_TO_WHITE`: the owner's A/B, 2026-11-30). -->
				<circle cx="50" cy="75" r="2.2" fill="none" stroke="currentColor" class="text-fg-2" stroke-width="0.6" />
			</svg>
			<span class="pointer-events-none absolute bottom-1.5 left-2 text-xs text-fg-2">Brightness</span>
			<span class="pointer-events-none absolute right-2 bottom-1.5 text-xs text-fg-2">Channels →</span>
			<span class="pointer-events-none absolute top-1.5 left-2 text-xs text-fg-2">↑ To white</span>
			{#if corner}
				<!-- A tap here opens it, and never moves the marker. -->
				<div class="absolute top-0.5 right-0.5" role="presentation" onpointerdown={(e) => e.stopPropagation()}>{@render corner()}</div>
			{/if}
			<span
				class="pointer-events-none absolute size-5 -translate-x-1/2 translate-y-1/2 rounded-full border-2 border-fg bg-fg/25 shadow"
				style:left="{x}%"
				style:bottom="{y}%"
			></span>
		</div>
		{#if fill}<div class="grid w-20 shrink-0 content-start gap-2 text-sm text-fg-2">{@render fields()}</div>{/if}
	</div>
	{#if !fill}<div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-sm text-fg-2">{@render fields()}</div>{/if}
	{@render aside?.()}
</div>
