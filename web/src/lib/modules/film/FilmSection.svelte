<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A scanned film negative's own controls (module `film`; DESIGN.md §7, "Negatives"), under B&W and film's Medium menu
when Film negative is chosen there: inverted by its density, its base picked from the rebate, its contrast γ. A RAW
only; the menu doesn't offer a negative for a developed file. -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import type { SectionProps } from '$lib/ui/sections/section';

	let {
		edit,
		onchange,
		oncommit,
		pickingBase,
		onpickbase
	}: SectionProps & {
		/** The film-base eyedropper waiting for a tap; undefined where it can't work (read only). */
		pickingBase?: boolean;
		onpickbase?: (on: boolean) => void;
	} = $props();
</script>

{#if edit.negative}
	<div class="grid gap-2">
		{#if pickingBase !== undefined}
			<div class="flex flex-wrap items-center gap-1.5 text-xs">
				<button type="button" aria-pressed={pickingBase} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 {chipLook(pickingBase)}" onclick={() => onpickbase?.(!pickingBase)}>Pick the film base</button>
			</div>
		{/if}
		<Slider id="negative-gamma" term="negative" label="Film contrast (γ)" value={edit.negative.gamma} {...span('negative.gamma')} step={0.01} defaultValue={0.6} format={(v) => decimals(v, 2)} onchange={(v) => onchange((e) => { if (e.negative) e.negative.gamma = v; })} {oncommit} />
		{#if pickingBase}
			<p class="text-xs text-muted">Tap the film between frames, or its unexposed edge.</p>
		{:else}
			<!-- 15 words or fewer (the owner, 2026-12-17), the whole of it a tap away. -->
			<Help>
				Colour negative is about γ 0.6. Then set the white balance on something grey.
				{#snippet more()}<p>Inverted by density: the base (the clear film, orange mask and all) is divided out and γ, the film's contrast, undone. Colour negative is about 0.6. Set the white balance on something grey afterwards.</p>{/snippet}
			</Help>
		{/if}
	</div>
{/if}
