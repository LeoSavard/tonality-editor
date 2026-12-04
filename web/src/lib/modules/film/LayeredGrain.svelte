<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Grain per dye layer (module `film`; DESIGN.md §7, "Grain"): colour film's three emulsions each grained on their
own. Shown under the grain sliders while the rendering is colour film. -->
<script lang="ts">
	import Help from '$lib/ui/kit/Help.svelte';
	import type { SectionProps } from '$lib/ui/sections/section';

	let { edit, onchange, oncommit }: SectionProps = $props();

	function toggle() {
		onchange((e) => {
			if (!e.grain) return;
			if (e.grain.layered) delete e.grain.layered;
			else e.grain.layered = true;
		});
		oncommit();
	}
</script>

{#if edit.grain && edit.film && !edit.monochrome}
	<button type="button" aria-pressed={!!edit.grain.layered} class="inline-flex min-h-control min-w-control items-center justify-center w-fit rounded-control px-2.5 py-1 text-xs {edit.grain.layered ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" onclick={toggle}>Dye layers</button>
	<Help>Colour film has three emulsions, each grained on its own: with Dye layers each colour flickers by its own layer's density, as on film; off, one grain for all three.</Help>
{/if}
