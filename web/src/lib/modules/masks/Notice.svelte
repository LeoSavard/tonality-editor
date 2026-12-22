<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Under Masks → Add (module `masks`): nothing runs before a model's mask is chosen (the owner, 2026-12-01). Where
the server names its masks (`maskNames`), Add lists them from the start and choosing one asks the models; else the
button here asks. Then that they are being made, then the faces found and which model made what, with "Refine
edges", the second step (the owner, 2026-12-04), what a chosen mask found nothing of, and why the masks couldn't be
made when they couldn't. -->
<script lang="ts">
	import Info from '$lib/ui/kit/Info.svelte';
	import type { MaskSet } from './library';
	import { maskLabel } from '$lib/masks';

	let {
		set,
		asked,
		offered = false,
		missing = [],
		onask,
		refining = false,
		onrefine,
		onretry,
		disabled = false
	}: {
		set: MaskSet | null;
		asked: boolean;
		/** Add already lists the model masks: choosing one asks the models, so no button is needed here. */
		offered?: boolean;
		/** The masks chosen that the models found nothing of in this photo. */
		missing?: string[];
		onask: () => void; refining?: boolean; onrefine?: () => void; onretry?: () => void; disabled?: boolean } = $props();

	/** Each model with the masks it made, in the order they are listed: "BiRefNet, its edges refined by ViTMatte: subject". */
	const LABELS: Record<string, string> = { subject: 'subject', skin: 'skin', 'face-skin': 'face skin', 'body-skin': 'body skin', hair: 'hair', clothes: 'clothes', person: 'each person', depth: 'depth', sky: 'sky', faces: 'faces' };
	const credits = $derived.by(() => {
		const by = new Map<string, string[]>();
		for (const mask of Object.keys(LABELS)) {
			const model = set?.madeBy?.[mask];
			if (!model) continue;
			// Each person's mask (`person-1`…) is credited once, as "each person".
			if (mask === 'person' ? !set?.names.some((n) => n.startsWith('person-')) : mask !== 'faces' && !set?.names.includes(mask)) continue;
			if (mask === 'faces' && !set?.faces.length) continue;
			by.set(model, [...(by.get(model) ?? []), LABELS[mask] ?? mask]);
		}
		return [...by].map(([model, masks]) => ({ model, masks: masks.join(', ') }));
	});
</script>

{#if set === null && !asked && offered}
	<!-- Faces and the subject for focus peaking, without adding a mask: the models asked alone. -->
	<p class="flex flex-wrap items-center gap-x-1.5 text-xs text-fg-2">
		The models find these when one is chosen, once per photo.
		<button type="button" {disabled} class="inline-flex min-h-control items-center rounded-control px-1.5 text-fg underline underline-offset-2 disabled:opacity-40" onclick={onask}>Find them now</button>
	</p>
{:else if set === null && !asked}
	<div class="grid gap-1">
		<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg disabled:opacity-40" onclick={onask}>ML-assisted masks</button>
		<p class="text-xs text-fg-2">Finds subject, skin, hair, clothes, sky and depth with the server's models. <Info term="masks" label="a mask" /></p>
	</div>
{:else if set === null}
	<p class="text-xs text-fg-2">Finding the masks… The first run on a new server takes a few minutes.</p>
{:else if set.failed && !set.available}
	<div class="grid gap-1" role="alert">
		<p class="text-xs text-danger">The masks couldn't be made: {set.failed}</p>
		{#if onretry}<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg disabled:opacity-40" onclick={onretry}>Try again</button>{/if}
	</div>
{:else}
	{#if missing.length}<p class="text-xs text-fg-2">No {missing.map((m) => LABELS[m] ?? maskLabel(m).toLowerCase()).join(' or ')} found in this photo.</p>{/if}
	{#if set.faces.length}<p class="text-xs text-muted">{set.faces.length} {set.faces.length === 1 ? 'face' : 'faces'} found.</p>{/if}
	{#if credits.length}
		<div class="flex items-start gap-1">
			<ul class="grid gap-0.5 text-xs text-fg-2">
				{#each credits as c (c.model)}<li><span class="text-fg">{c.model}</span>: {c.masks}</li>{/each}
			</ul>
			<Info term="mask-models" label="which model made a mask" />
		</div>
	{/if}
	{#if refining}
		<p class="text-xs text-fg-2">Refining the subject's edges…</p>
	{:else if set.refinable && onrefine}
		<div class="grid gap-1">
			<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg disabled:opacity-40" onclick={onrefine}>Refine edges</button>
			<p class="text-xs text-fg-2">ViTMatte redraws soft edges: hair and fur. A few seconds.</p>
		</div>
	{/if}
	{#if set.failed}<p class="text-xs text-danger" role="alert">Refining didn't work: {set.failed}</p>{/if}
{/if}
