<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Over the viewport when the edit needs what this install doesn't have (DESIGN.md §4, "What an edit needs"): the
photo isn't rendered as something it isn't. It says what is missing and offers, for each thing a module can load,
that module's own way to load it (`load`), or to go on editing without all of it (`onwithout`). The core knows no
module's specifics: a module that can load something passes its control in. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import type { Need } from '$lib/generated/edit/Need';

	type Props = {
		missing: Need[];
		/** A module's control for loading `need` here; nothing for a need no module present can load. */
		load?: Snippet<[Need]>;
		onwithout: () => void;
		busy?: boolean;
		readOnly?: boolean;
	};
	let { missing, load, onwithout, busy = false, readOnly = false }: Props = $props();

	/** The modules by their feature names, as the person knows them. */
	const MODULES: Record<string, string> = {
		film: 'Film: negatives, stocks and developers',
		luts: 'Look LUTs',
		masks: 'Model masks: subject, sky, people, depth',
		depth: 'Depth effects: lens blur and haze'
	};

	/** A stock or a LUT whose module is missing too is said once, as the module. */
	const shown = $derived(missing.filter((n) => n.kind === 'module' || !missing.some((m) => m.kind === 'module' && m.name === (n.kind === 'stock' ? 'film' : 'luts'))));
</script>

<div class="absolute inset-0 z-20 flex items-center justify-center bg-ground p-4" role="alertdialog" aria-label="Incomplete edit">
	<div class="grid w-full max-w-md gap-3 rounded bg-panel p-4 text-sm text-fg">
		<p class="font-medium">This edit can't be shown here</p>
		<p class="text-xs text-fg-2">It was made with something this install doesn't have, and a photo is never shown as something it isn't. Load what is missing, or go on editing without it.</p>
		<ul class="grid gap-2">
			{#each shown as n, i (i)}
				<li class="grid gap-1.5 rounded bg-raised p-2 text-xs">
					{#if n.kind === 'module'}
						<span><span class="font-medium">{MODULES[n.name] ?? n.name}</span>: this build of Tonalité doesn't include it.</span>
					{:else if n.kind === 'stock'}
						<span>The film stock <span class="font-medium">“{n.id}”</span>: its file isn't in this install.</span>
					{:else}
						<span>The LUT <span class="font-medium">“{n.name}”</span>: it isn't in this install.</span>
					{/if}
					{#if load && !readOnly}{@render load(n)}{/if}
				</li>
			{/each}
		</ul>
		{#if !readOnly}
			<div class="grid gap-1">
				<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center justify-self-start rounded-control bg-fg px-3 py-1.5 text-xs text-ground disabled:opacity-40" disabled={busy} onclick={onwithout}>Edit without {shown.length === 1 ? 'it' : 'them'}</button>
				<p class="text-xs text-muted">Takes those parts out and keeps the rest of the edit, as a new version: the one with them stays in History.</p>
			</div>
		{/if}
	</div>
</div>
