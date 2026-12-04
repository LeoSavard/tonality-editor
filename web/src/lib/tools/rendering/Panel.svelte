<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Tone rendering: the pad that chooses the math of the tone stage (`Tone::per_channel`, `Tone::to_white`) and how colour
beyond the display meets its edge (`Tone::gamut_map`), wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what it needs are in `$lib/editor/catalog.ts`.
On an upright phone the pad fills the tool sheet. -->
<script lang="ts">
	import TonePad from '$lib/ui/TonePad.svelte';
	import Slider from '$lib/ui/Slider.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const fill = $derived(ed.layout === 'phone');
	const developed = $derived(ed.meta?.info.sourceKind === 'developed');
	const x = $derived(Math.round(ed.edit?.tone.perChannel ?? 0));
	const y = $derived(Math.round(ed.edit?.tone.toWhite ?? 0));

	const gamut = $derived(Math.round(ed.edit?.tone.gamutMap ?? 0));

	function setGamut(v: number) {
		ed.update((e) => {
			e.tone.gamutMap = v;
		});
	}

	function set(nx: number, ny: number) {
		ed.update((e) => {
			e.tone.perChannel = nx;
			e.tone.toWhite = ny;
		});
	}
</script>

{#if ed.edit}
	<!-- On a phone the explanation is the ⓘ's, in the pad's corner: the pad takes the sheet's height. -->
	<div class="grid min-w-0 grid-cols-[minmax(0,1fr)] gap-2 {fill ? 'h-full min-h-0' : ''} {fill ? (developed ? 'grid-rows-[auto_minmax(0,1fr)]' : 'grid-rows-[minmax(0,1fr)]') : ''}">
		{#if developed || !fill}
			<p class="text-xs leading-snug text-fg-2">
				{#if developed}
					A JPEG, HEIC or other developed file keeps the tones it was given; the pad acts on RAW files.
				{:else}
					Drag the marker. Right: the curves act on red, green and blue apart, so contrast adds colour. Up: bright colours run to white. A new photo starts at X 50, Y 25, the cameras' average.
				{/if}
			</p>
		{/if}
		<TonePad {x} {y} {fill} disabled={developed || ed.readOnly} onchange={set} oncommit={ed.committed}>
			{#snippet corner()}<Info term="tone-rendering" label="Tone rendering" />{/snippet}
			{#snippet aside()}
				<Slider
					id="gamut-map"
					term="gamut-mapping"
					label="Out-of-gamut colour"
					value={gamut}
					min={0}
					max={100}
					defaultValue={100}
					disabled={developed || ed.readOnly}
					format={(v) => (v === 0 ? 'Clip' : `${Math.round(v)}`)}
					onchange={setGamut}
					oncommit={ed.committed}
				/>
			{/snippet}
		</TonePad>
	</div>
{/if}
