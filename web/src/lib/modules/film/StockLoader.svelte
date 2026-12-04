<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Loading the stock an edit names, from the incomplete-edit overlay (module `film`): its file imported here, with the
way to make one if nobody has it. A file for another stock is imported but not taken in its place. -->
<script lang="ts">
	import type { Need } from '$lib/generated/edit/Need';
	import { importStock } from './stocks';

	let { need, onloaded }: { need: Extract<Need, { kind: 'stock' }>; onloaded: () => void } = $props();

	let input: HTMLInputElement | undefined = $state();
	let error = $state('');
	let busy = $state(false);

	async function picked() {
		const file = input?.files?.[0];
		if (!file) return;
		busy = true;
		error = '';
		try {
			const info = await importStock(file);
			if (info.id !== need.id) error = `That file is another stock (“${info.name}”, ${info.id}); it is kept with your stocks. This edit was made with “${need.id}”.`;
			else onloaded();
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
			if (input) input.value = '';
		}
	}
</script>

<div class="flex flex-wrap items-center gap-2">
	<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1 disabled:opacity-40" disabled={busy} onclick={() => input?.click()}>Import its file…</button>
	<input bind:this={input} type="file" accept=".json,application/json" class="hidden" aria-label="Stock file for this edit" onchange={picked} />
	<a href="/help/stocks" class="text-fg-2 underline">How to get a stock file</a>
</div>
{#if error}<p class="text-danger" role="alert">{error}</p>{/if}
