<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
Black and white, and with the film module film: this tool's controls, wired to the editor (`$lib/editor`). Which group it sits in, what it is called and what
it needs are in `$lib/editor/catalog.ts`. -->
<script lang="ts">
	import MonoSection from '$lib/ui/sections/MonoSection.svelte';
	import { hasModule } from '$lib/modules';
	import FilmRendering from '$lib/modules/film/FilmRendering.svelte';
	import FilmSection from '$lib/modules/film/FilmSection.svelte';
	import { startColourFilm } from '$lib/modules/film/look';
	import { takeNegativeOff } from '$lib/modules/film/negative';
	import LayeredGrain from '$lib/modules/film/LayeredGrain.svelte';
	import StockControls from '$lib/modules/film/StockControls.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
	const hasFilm = $derived(hasModule(ed.capabilities, 'film'));
	// The film-base eyedropper is put away with the negative it was for.
	$effect(() => {
		if (!ed.edit?.negative && ed.pickingBase) ed.pickingBase = false;
	});
</script>

{#if ed.edit}
	<MonoSection
		edit={ed.edit}
		onchange={ed.update}
		oncommit={ed.committed}
		colourFilm={hasFilm && !ed.developed ? startColourFilm : undefined}
		onnegative={hasFilm && !ed.developed && !ed.readOnly ? () => ed.setNegative(true) : undefined}
		negativeOff={takeNegativeOff}
	>
		{#snippet negative()}
			{#if hasFilm}<FilmSection edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} pickingBase={ed.readOnly ? undefined : ed.pickingBase} onpickbase={(on) => (ed.pickingBase = on)} />{/if}
		{/snippet}
		{#snippet film()}
			{#if hasFilm}<StockControls edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
		{/snippet}
		{#snippet colour()}
			{#if hasFilm}<FilmRendering edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} developed={ed.developed} />{/if}
		{/snippet}
		{#snippet layers()}
			{#if hasFilm}<LayeredGrain edit={ed.edit!} onchange={ed.update} oncommit={ed.committed} />{/if}
		{/snippet}
	</MonoSection>
{/if}
