<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Grain per dye layer (module `film`; DESIGN.md §7, "Grain"): colour film's three emulsions each grained on their
own. Shown under the grain sliders while the rendering is colour film. -->
<script lang="ts">
	import { chipLook } from '$lib/ui/kit/look';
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
	<button type="button" aria-pressed={!!edit.grain.layered} class="inline-flex min-h-control min-w-control items-center justify-center w-fit rounded-control px-2.5 py-1 text-xs {chipLook(!!edit.grain.layered)}" onclick={toggle}>Dye layers</button>
	<Help>Dye layers: each colour gets its own grain, as on film.</Help>
{/if}
