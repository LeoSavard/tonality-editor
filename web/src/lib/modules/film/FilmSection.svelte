<!-- SPDX-License-Identifier: Apache-2.0
Film (module `film`; DESIGN.md §7, "Negatives"): a film negative, inverted by its density — its base picked from
the rebate, its contrast γ. -->
<script lang="ts">
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import type { SectionProps } from '$lib/ui/sections/section';

	let {
		edit,
		onchange,
		oncommit,
		developed,
		onnegative,
		pickingBase,
		onpickbase
	}: SectionProps & {
		developed: boolean;
		/** Treat the photo as a film negative, or not; the page sets the base and the balance it starts from. */
		onnegative?: (on: boolean) => void;
		/** The film-base eyedropper waiting for a tap; undefined where it can't work. */
		pickingBase?: boolean;
		onpickbase?: (on: boolean) => void;
	} = $props();
</script>

<div class="grid gap-2">
	{#if developed}
		<p class="text-xs text-muted">A negative is inverted from the camera's raw light; this photo is a developed file.</p>
	{:else if !onnegative}
		<p class="text-xs text-muted">{edit.negative ? 'Inverted as a film negative.' : 'A positive.'}</p>
	{:else}
		<p class="text-[11px] font-medium tracking-wide text-muted uppercase">Negative</p>
		<div class="flex flex-wrap items-center gap-1.5 text-xs">
			<button type="button" aria-pressed={!!edit.negative} class="rounded-full px-2.5 py-1 {edit.negative ? 'bg-fg text-ground' : 'bg-raised text-fg'}" onclick={() => onnegative(!edit.negative)}>Film negative</button>
			{#if edit.negative && pickingBase !== undefined}
				<button type="button" aria-pressed={pickingBase} class="rounded-full px-2.5 py-1 {pickingBase ? 'bg-fg text-ground' : 'bg-raised text-fg'}" onclick={() => onpickbase?.(!pickingBase)}>Pick the film base</button>
			{/if}
		</div>
		{#if edit.negative}
			<Slider id="negative-gamma" label="Film contrast (γ)" value={edit.negative.gamma} min={0.3} max={1.5} step={0.01} defaultValue={0.6} format={(v) => decimals(v, 2)} onchange={(v) => onchange((e) => { if (e.negative) e.negative.gamma = v; })} {oncommit} />
			<p class="text-xs text-muted">{pickingBase ? 'Tap the film between frames, or its unexposed edge.' : "Inverted by density: the base (the clear film, orange mask and all) is divided out and γ, the film's contrast, undone. Colour negative is about 0.6. Set the white balance on something grey afterwards."}</p>
		{/if}
	{/if}
</div>
