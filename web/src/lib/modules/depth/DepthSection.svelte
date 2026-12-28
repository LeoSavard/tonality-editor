<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Lens blur and haze by distance (module `depth`; DESIGN.md §15, "Depth effects"), from the depth mask the models
make (module `masks`). -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals, signed } from '$lib/ui/format';
	import type { SectionProps } from '$lib/ui/sections/section';

	type Props = SectionProps & {
		/** Whether this photo has a depth mask: null until the masks are made. */
		available: boolean | null;
		/** Whether the models were asked for this photo's masks: nothing runs before (the owner, 2026-12-01). */
		asked: boolean;
		onask: () => void;
		/** The model the depth came from. */
		madeBy?: string;
		/** Tap-to-focus waiting for a tap on the photo; undefined where it can't work (no WebGPU, read-only). */
		picking?: boolean;
		onpick?: (on: boolean) => void;
	};
	let { edit, onchange, oncommit, available, asked, onask, madeBy, picking, onpick }: Props = $props();

	const BLUR = { amount: 0, focus: 100, range: 10 };
	const blur = $derived(edit.lensBlur ?? BLUR);

	function setBlur(patch: Partial<typeof BLUR>) {
		onchange((e) => {
			const next = { ...(e.lensBlur ?? BLUR), ...patch };
			// No blur is no field: the edit then reads as one made before lens blur existed.
			if (next.amount > 0) e.lensBlur = next;
			else delete e.lensBlur;
		});
	}
</script>

{#if available === null && !asked}
	<div class="grid gap-1">
		<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg" onclick={onask}>ML-assisted depth</button>
		<p class="text-xs text-fg-2">Lens blur and haze need a depth map; the models make it. <Info term="depth-effects" label="lens blur" /></p>
	</div>
{:else if available === null}
	<p class="text-xs text-fg-2">Finding the depth… The first run on a new server takes a few minutes.</p>
{:else if !available}
	<p class="text-xs text-fg-2">No depth model on this server. Settings → Models adds one.</p>
{:else}
	<div class="grid gap-2">
		{#if madeBy}<p class="text-xs text-fg-2">Depth from {madeBy}.</p>{/if}
		<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Lens blur</p>
		<Slider id="blur-amount" term="depth-effects" label="Amount" value={blur.amount} {...span('lensBlur.amount')} defaultValue={0} format={(v) => decimals(v)} onchange={(v) => setBlur({ amount: v })} {oncommit} />
		{#if blur.amount > 0}
			<div class="flex items-center gap-1 text-xs">
				<span class="text-fg-2">Focus</span>
				<span class="flex-1"></span>
				{#if picking !== undefined}
					<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2 py-1 {chipLook(picking, 'border border-transparent text-fg-2 hover:bg-raised')}" aria-pressed={picking} onclick={() => onpick?.(!picking)}>Tap to focus</button>
				{/if}
			</div>
			{#if picking}<p class="text-xs text-fg-2">Tap what should be sharp. Esc cancels.</p>{/if}
			<Slider id="blur-focus" label="Focus distance" value={blur.focus} {...span('lensBlur.focus')} defaultValue={100} format={(v) => decimals(v)} onchange={(v) => setBlur({ focus: v })} {oncommit} />
			<Slider id="blur-range" label="Depth of field" value={blur.range} {...span('lensBlur.range')} defaultValue={10} format={(v) => decimals(v)} onchange={(v) => setBlur({ range: v })} {oncommit} />
			<Help>Focus: 0 farthest, 100 nearest. Depth of field: how much around it stays sharp.</Help>
		{/if}
		<p class="pt-2 text-xs font-medium tracking-wide text-muted uppercase">Atmosphere</p>
		<Slider id="haze" label="Haze" value={edit.haze ?? 0} {...span('haze')} defaultValue={0} bipolar format={(v) => signed(v)} onchange={(v) => onchange((e) => { if (v) e.haze = v; else delete e.haze; })} {oncommit} />
		<Help>Haze grows with distance; below 0 removes it.</Help>
	</div>
{/if}
