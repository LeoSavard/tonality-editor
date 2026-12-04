<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Black and white, and with the film module film: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import MonoSection from '$lib/ui/sections/MonoSection.svelte';
	import { hasModule } from '$lib/modules';
	import FilmRendering from '$lib/modules/film/FilmRendering.svelte';
	import FilmSection from '$lib/modules/film/FilmSection.svelte';
	import { startColourFilm } from '$lib/modules/film/look';
	import LayeredGrain from '$lib/modules/film/LayeredGrain.svelte';
	import StockControls from '$lib/modules/film/StockControls.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#if ed.edit}
	<MonoSection edit={ed.edit} onchange={ed.update} oncommit={ed.committed} colourFilm={hasModule(ed.capabilities, 'film') && !ed.developed ? startColourFilm : undefined}>
		{#snippet negative()}
			{#if hasModule(ed.capabilities, 'film')}<FilmSection edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} onnegative={ed.fallback || ed.readOnly ? undefined : ed.setNegative} pickingBase={ed.fallback || ed.readOnly ? undefined : ed.pickingBase} onpickbase={(on) => (ed.pickingBase = on)} />{/if}
		{/snippet}
		{#snippet film()}
			{#if hasModule(ed.capabilities, 'film')}<StockControls edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
		{/snippet}
		{#snippet colour()}
			{#if hasModule(ed.capabilities, 'film')}<FilmRendering edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} />{/if}
		{/snippet}
		{#snippet layers()}
			{#if hasModule(ed.capabilities, 'film')}<LayeredGrain edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
		{/snippet}
	</MonoSection>
{/if}
