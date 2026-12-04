<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Loading the LUT an edit names, from the incomplete-edit overlay (module `luts`): the same .cube file uploaded
here. A LUT is known by its file's hash, so another file is another look and is not taken in its place. -->
<script lang="ts">
	import type { Need } from '$lib/generated/edit/Need';
	import { forget, upload } from './luts';

	let { need, onloaded }: { need: Extract<Need, { kind: 'lut' }>; onloaded: () => void } = $props();

	let input: HTMLInputElement | undefined = $state();
	let error = $state('');
	let busy = $state(false);

	async function picked() {
		const file = input?.files?.[0];
		if (!file) return;
		busy = true;
		error = '';
		try {
			const info = await upload(file);
			if (info.id !== need.id) error = `That file is another LUT (“${info.name}”): this edit was made with “${need.name}”. It is kept with your LUTs.`;
			else {
				forget(need.id);
				onloaded();
			}
		} catch (e) {
			error = e instanceof Error ? e.message : String(e);
		} finally {
			busy = false;
			if (input) input.value = '';
		}
	}
</script>

<div class="flex flex-wrap items-center gap-2">
	<button type="button" class="inline-flex min-h-control min-w-control items-center justify-center rounded-control bg-panel px-2.5 py-1 disabled:opacity-40" disabled={busy} onclick={() => input?.click()}>Upload its .cube file…</button>
	<input bind:this={input} type="file" accept=".cube" class="hidden" aria-label="LUT file" onchange={picked} />
</div>
{#if error}<p class="text-danger" role="alert">{error}</p>{/if}
