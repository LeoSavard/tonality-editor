<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Under the tools while the Transform tool is on (module `video-editor`; docs/VIDEO.md, "Transform"), the phone's
`TransformRow`: Crop (the edges' handles crop the clip), the reading ("120 % · 15° · cropped"), an overlay's Opacity,
and Reset (the clip as the timeline fits it, uncropped). -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import type { Timeline, Transform } from '../storyline';
	import type { Sel } from './compose';
	import { isIdentity, reading, whole } from './transform';

	type Props = {
		timeline: Timeline;
		/** What the tool is on: a storyline clip or an overlay. */
		selection: Sel;
		cropping: boolean;
		oncrop: (on: boolean) => void;
		ontransform: (s: Sel, t: Transform, done: boolean) => void;
		/** An overlay's opacity as its slider moves (`done`: let go, and kept). */
		onopacity: (s: Sel, value: number, done: boolean) => void;
	};
	let { timeline, selection, cropping, oncrop, ontransform, onopacity }: Props = $props();

	const overlay = $derived(selection.kind === 'overlay' ? (timeline.overlays?.[selection.index] ?? null) : null);
	const t = $derived(whole(selection.kind === 'item' ? timeline.items[selection.index]?.transform : overlay?.transform));
	const opacity = $derived(Math.min(Math.max(overlay?.opacity ?? 1, 0), 1));
</script>

<div class="flex min-w-0 items-center gap-2" data-transform="row">
	<IconButton icon="crop" label="Crop" show pressed={cropping} title="The edges' handles crop the clip" onclick={() => oncrop(!cropping)} />
	<span class="shrink-0 text-xs whitespace-nowrap text-fg-2 tabular-nums" data-transform="reading">{reading(t)}</span>
	{#if overlay}
		<!-- How much the overlay covers what is under it. -->
		<input
			type="range"
			class="h-8 min-w-16 flex-1 accent-pick"
			min="0"
			max="1"
			step="0.01"
			value={opacity}
			aria-label="Opacity"
			aria-valuetext="{Math.round(opacity * 100)} %"
			title="Opacity"
			oninput={(e) => onopacity(selection, +e.currentTarget.value, false)}
			onchange={(e) => onopacity(selection, +e.currentTarget.value, true)}
		/>
	{:else}
		<span class="flex-1"></span>
	{/if}
	<Button disabled={isIdentity(t)} title="The clip as the timeline fits it, uncropped" onclick={() => ontransform(selection, {}, true)}>Reset</Button>
</div>
