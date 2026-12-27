<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What the model masks add to a mask layer (module `masks`): a colour range kept to skin, and a depth layer's band of
distance. -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { decimals } from '$lib/ui/format';
	import { COLOR } from '$lib/masks';
	import type { MaskAdjustment } from '$lib/types';
	import { DEPTH, type MaskSet } from './library';

	type Props = {
		layer: MaskAdjustment;
		i: number;
		set: MaskSet | null;
		disabled?: boolean;
		onchange: (index: number, patch: Partial<MaskAdjustment>) => void;
		oncommit: () => void;
	};
	let { layer, i, set, disabled = false, onchange, oncommit }: Props = $props();

	const chip = (on: boolean) => `inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 ${chipLook(on)}`;
</script>

{#if layer.mask === COLOR && layer.color && set?.names.includes('skin')}
	{@const c = layer.color}
	<!-- A switch, as the phone has it: one chip, the range anywhere while it is off (docs/UI.md, "Interaction rules"). -->
	<div class="flex items-center gap-1.5 text-xs">
		<button type="button" aria-pressed={c.within === 'skin'} {disabled} class="{chip(c.within === 'skin')} disabled:opacity-40" onclick={() => { onchange(i, { color: { ...c, within: c.within === 'skin' ? undefined : 'skin' } }); oncommit(); }}>On skin</button>
	</div>
	<p class="text-xs text-muted">On skin keeps the range to people.</p>
{/if}
{#if layer.mask === DEPTH}
	{@const r = layer.range ?? { from: 0, to: 100, feather: 0 }}
	<p class="pt-1 text-xs font-medium tracking-wide text-muted uppercase">Distance</p>
	<Help>0 farthest, 100 nearest. Show the mask to see the band.</Help>
	<Slider id="mask-depth-near" label="Near edge" value={r.to} {...span('masks[].range.to')} defaultValue={100} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { range: { ...r, to: v } })} {oncommit} />
	<Slider id="mask-depth-far" label="Far edge" value={r.from} {...span('masks[].range.from')} defaultValue={50} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { range: { ...r, from: v } })} {oncommit} />
	<Slider id="mask-depth-feather" label="Feather" value={r.feather} {...span('masks[].range.feather')} defaultValue={15} {disabled} format={(v) => decimals(v)} onchange={(v) => onchange(i, { range: { ...r, feather: v } })} {oncommit} />
{/if}
