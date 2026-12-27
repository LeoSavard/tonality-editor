<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Crop and straighten (DESIGN.md §15). The geometry is fitted by the page — it needs the picture's size and the
colour packer — so this section only asks for changes; the crop itself is drawn on the photo (CropOverlay). -->
<script lang="ts">
	import { span } from '$lib/state/ranges';
	import { chipLook } from '$lib/ui/kit/look';
	import Help from '$lib/ui/kit/Help.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import { signed } from '$lib/ui/format';
	import { NO_GEOMETRY, isNoGeometry } from '$lib/state/edit-view';
	import type { EditParams, Geometry } from '$lib/types';

	type Props = {
		edit: EditParams;
		readOnly: boolean;
		/** The photo's own proportions in the output's orientation. */
		originalRatio: number;
		/** Change the geometry; the page fits the crop to it. */
		ongeometry: (patch: Partial<Geometry>) => void;
		onturn: (by: 1 | -1) => void;
		onreset: () => void;
		oncommit: () => void;
		/** Stand the photo up by its own lines; resolves false when it hasn't the lines for it. Absent without WebGPU. */
		onupright?: (mode: 'level' | 'vertical' | 'full') => Promise<boolean>;
		/** There is room for the proportions as a row of their own (a desktop's panel), so they aren't folded away. */
		roomy?: boolean;
	};
	let { edit, readOnly, originalRatio, ongeometry, onturn, onreset, oncommit, onupright, roomy = false }: Props = $props();
	let uprightNote = $state('');
	async function upright(mode: 'level' | 'vertical' | 'full') {
		uprightNote = '';
		if (!(await onupright!(mode))) uprightNote = 'Not enough straight lines in this photo for that.';
	}

	const g = $derived(edit.geometry ?? NO_GEOMETRY);
	const ratios = $derived([{ label: 'Free', value: 0 }, { label: 'Original', value: originalRatio }, { label: '1:1', value: 1 }, { label: '4:5', value: 4 / 5 }, { label: '3:2', value: 3 / 2 }, { label: '16:9', value: 16 / 9 }]);
	const isOn = (r: { label: string; value: number }) =>
		r.value === 0 ? !g.ratio : Math.abs(g.ratio - r.value) < 1e-3 || (r.label !== 'Original' && Math.abs(g.ratio - 1 / r.value) < 1e-3 && r.value !== 1);
	/** What the folded pill says: the proportions chosen, the way round they are now (3:2 or 2:3). */
	const current = $derived.by(() => {
		const r = ratios.find(isOn);
		if (!r || r.value === 0 || r.label === 'Original' || r.value === 1) return r?.label ?? 'Custom';
		const [a, b] = r.label.split(':');
		return g.ratio > 1 === r.value > 1 ? r.label : `${b}:${a}`;
	});
	// On a phone the proportions fold into one pill (the owner, 2026-11-19): they are chosen once, and six pills took
	// two rows. A desktop's panel has room for them in one row, so they are one click there (docs/UX-REVIEW-2.md).
	let choosing = $state(false);
	const shown = $derived(roomy || choosing);
	const once = (patch: Partial<Geometry>) => {
		ongeometry(patch);
		oncommit();
	};
</script>

{#snippet resetButton()}
	<button type="button" disabled={readOnly || (isNoGeometry(edit.geometry) && !edit.geometry?.ratio)} class="ml-auto inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg-2 disabled:opacity-40" onclick={onreset}>Reset</button>
{/snippet}

<div class="grid gap-2">
	<div class="flex flex-wrap gap-1.5 text-xs">
		{#if !roomy}<button type="button" disabled={readOnly} aria-expanded={choosing} aria-controls="crop-proportions" class="inline-flex min-h-control min-w-control items-center justify-center gap-1.5 rounded-control px-2.5 py-1 {chipLook(choosing)}" onclick={() => (choosing = !choosing)}>
			<svg viewBox="0 0 16 16" class="size-4" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"><path d="M4 1.5v10.5h10.5M1.5 4H12v10.5" /></svg>
			<span class="sr-only">Proportions:</span><span class="text-[0.6875rem] {choosing ? '' : 'text-fg-2'}">{current}</span>
		</button>{/if}
		<button type="button" disabled={readOnly || !g.ratio || g.ratio === 1} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg-2 disabled:opacity-40" aria-label="Swap portrait and landscape" title="Swap portrait and landscape" onclick={() => once({ ratio: 1 / g.ratio })}>⇄</button>
		<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg" onclick={() => onturn(-1)}>⟲ Left</button>
		<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg" onclick={() => onturn(1)}>⟳ Right</button>
		<button type="button" disabled={readOnly} aria-pressed={g.flip} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control px-2.5 py-1 {chipLook(!!g.flip)}" onclick={() => once({ flip: !g.flip })}>Mirror</button>
		{#if !onupright}{@render resetButton()}{/if}
	</div>
	{#if shown}
		<!-- In the desktop's row, a little closer together, so the six fit the panel's usual width in one line. -->
		<div id="crop-proportions" class="flex flex-wrap items-center text-xs {roomy ? 'gap-1' : 'gap-1.5'}" role="radiogroup" aria-label="Crop proportions">
			{#each ratios as r (r.label)}
				{@const on = isOn(r)}
				<button type="button" role="radio" aria-checked={on} disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control py-1 {roomy ? 'px-2' : 'px-2.5'} {chipLook(on)}" onclick={() => { once({ ratio: r.value }); choosing = false; }}>{r.label}</button>
			{/each}
		</div>
	{/if}
	{#if onupright}
		<div class="flex flex-wrap items-center gap-1.5 text-xs" role="group" aria-label="Upright">
			<span class="text-fg-2">Upright</span>
			<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg" onclick={() => upright('level')}>Level</button>
			<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg" onclick={() => upright('vertical')}>Vertical</button>
			<button type="button" disabled={readOnly} class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-raised px-2.5 py-1 text-fg" onclick={() => upright('full')}>Full</button>
			<!-- At the end of this row, which has room for it: on a phone the row above is full (the owner, 2026-11-19). -->
			{@render resetButton()}
		</div>
		{#if uprightNote}<p class="text-xs text-muted">{uprightNote}</p>{/if}
	{/if}
	<Slider id="geo-angle" term="crop" label="Straighten" value={g.angle} {...span('geometry.angle')} step={0.1} defaultValue={0} bipolar disabled={readOnly} format={(v) => `${signed(v, 1)}°`} onchange={(v) => ongeometry({ angle: v })} {oncommit} />
	<Slider id="geo-vertical" term="keystone" label="Vertical" value={g.vertical} {...span('geometry.vertical')} defaultValue={0} bipolar disabled={readOnly} format={(v) => signed(v)} onchange={(v) => ongeometry({ vertical: v })} {oncommit} />
	<Slider id="geo-horizontal" label="Horizontal" value={g.horizontal} {...span('geometry.horizontal')} defaultValue={0} bipolar disabled={readOnly} format={(v) => signed(v)} onchange={(v) => ongeometry({ horizontal: v })} {oncommit} />
	<Slider id="geo-aspect" label="Aspect" value={g.aspect} {...span('geometry.aspect')} defaultValue={0} bipolar disabled={readOnly} format={(v) => signed(v)} onchange={(v) => ongeometry({ aspect: v })} {oncommit} />
	<Help>Drag corners or edges to crop, inside to move.</Help>
</div>
