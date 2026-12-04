<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Under Masks → Add (module `masks`): the button that asks the models for this photo's masks — nothing runs before it
(the owner, 2026-12-01), then that they are being made, then the faces found and which model made what, with
"Refine edges", the second step (the owner, 2026-12-04), and why the masks couldn't be made when they couldn't. -->
<script lang="ts">
	import Info from '$lib/ui/kit/Info.svelte';
	import type { MaskSet } from './library';

	let {
		set,
		asked,
		onask,
		refining = false,
		onrefine,
		onretry,
		disabled = false
	}: { set: MaskSet | null; asked: boolean; onask: () => void; refining?: boolean; onrefine?: () => void; onretry?: () => void; disabled?: boolean } = $props();

	/** Each model with the masks it made, in the order they are listed: "BiRefNet, its edges refined by ViTMatte: subject". */
	const LABELS: Record<string, string> = { subject: 'subject', skin: 'skin', 'face-skin': 'face skin', 'body-skin': 'body skin', hair: 'hair', clothes: 'clothes', depth: 'depth', sky: 'sky', faces: 'faces' };
	const credits = $derived.by(() => {
		const by = new Map<string, string[]>();
		for (const mask of Object.keys(LABELS)) {
			const model = set?.madeBy?.[mask];
			if (!model) continue;
			if (mask !== 'faces' && !set?.names.includes(mask)) continue;
			if (mask === 'faces' && !set?.faces.length) continue;
			by.set(model, [...(by.get(model) ?? []), LABELS[mask] ?? mask]);
		}
		return [...by].map(([model, masks]) => ({ model, masks: masks.join(', ') }));
	});
</script>

{#if set === null && !asked}
	<div class="grid gap-1">
		<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg disabled:opacity-40" onclick={onask}>ML-assisted masks</button>
		<p class="text-xs text-fg-2">Finds the subject, skin, hair, clothes, sky and depth in this photo with the models. Brush, gradients and colour ranges don't need them.</p>
	</div>
{:else if set === null}
	<p class="text-xs text-fg-2">Finding the subject, skin, hair and depth in this photo… The first time on a new server takes a few minutes while the models tune themselves to its GPU.</p>
{:else if set.failed && !set.available}
	<div class="grid gap-1" role="alert">
		<p class="text-xs text-danger">The masks couldn't be made: {set.failed}</p>
		{#if onretry}<button type="button" {disabled} class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-raised px-2.5 py-1 text-xs text-fg disabled:opacity-40" onclick={onretry}>Try again</button>{/if}
	</div>
{:else}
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
			<p class="text-xs text-fg-2">ViTMatte redraws the subject's edge from the photo: hair, fur and soft outlines. A few seconds.</p>
		</div>
	{/if}
	{#if set.failed}<p class="text-xs text-danger" role="alert">Refining didn't work: {set.failed}</p>{/if}
{/if}
