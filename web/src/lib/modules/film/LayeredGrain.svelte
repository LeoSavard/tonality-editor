<!-- SPDX-License-Identifier: Apache-2.0
Grain per dye layer (module `film`; DESIGN.md §7, "Grain"): colour film's three emulsions each grained on their
own. Shown under the grain sliders while the rendering is colour film. -->
<script lang="ts">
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
	<button type="button" aria-pressed={!!edit.grain.layered} class="w-fit rounded-full px-2.5 py-1 text-xs {edit.grain.layered ? 'bg-fg text-ground' : 'bg-raised text-fg-2'}" onclick={toggle}>Dye layers</button>
	<p class="text-xs text-muted">Colour film has three emulsions, each grained on its own: with Dye layers each colour flickers by its own layer's density, as on film; off, one grain for all three.</p>
{/if}
