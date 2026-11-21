<!-- SPDX-License-Identifier: Apache-2.0
Tone rendering: the pad that chooses the math of the tone stage (`Tone::per_channel`, `Tone::to_white`), wired to the
editor (`$lib/editor`). Which group it sits in, what it is called and what it needs are in `$lib/editor/catalog.ts`.
On an upright phone the pad fills the tool sheet. -->
<script lang="ts">
	import TonePad from '$lib/ui/TonePad.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const fill = $derived(ed.layout === 'phone');
	const developed = $derived(ed.meta?.info.sourceKind === 'developed');
	const x = $derived(Math.round(ed.edit?.tone.perChannel ?? 0));
	const y = $derived(Math.round(ed.edit?.tone.toWhite ?? 0));

	function set(nx: number, ny: number) {
		ed.update((e) => {
			e.tone.perChannel = nx;
			e.tone.toWhite = ny;
		});
	}
</script>

{#if ed.edit}
	<!-- On a phone the explanation is the ⓘ's, in the pad's corner: the pad takes the sheet's height. -->
	<div class="grid gap-2 {fill ? 'h-full min-h-0' : ''} {fill && developed ? 'grid-rows-[auto_minmax(0,1fr)]' : ''}">
		{#if developed || !fill}
			<p class="text-xs leading-snug text-fg-2">
				{#if developed}
					A JPEG, HEIC or other developed file keeps the tones it was given; the pad acts on RAW files.
				{:else}
					Drag the marker. Right: the curves act on red, green and blue apart, so contrast adds colour. Up: bright colours run to white. The corner bottom left is the rendering every photo starts with.
				{/if}
			</p>
		{/if}
		<TonePad {x} {y} {fill} disabled={developed || ed.readOnly} onchange={set} oncommit={ed.committed}>
			{#snippet corner()}<Info term="tone-rendering" label="Tone rendering" />{/snippet}
		</TonePad>
	</div>
{/if}
