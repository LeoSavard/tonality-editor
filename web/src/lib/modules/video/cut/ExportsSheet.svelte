<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The timeline's exports (the ⋯ menu's Exports, the phone's `ExportsSheet`), as the server keeps them with its versions:
the newest first, from every device, each named as History names it ("Exported · AV1 · 0:26"), played here or
downloaded while the server has its film; one being made says how far it is, one failed says why, and one whose film
the server no longer has says so and offers nothing to play. -->
<script lang="ts">
	import { onMount } from 'svelte';
	import Sheet from '$lib/ui/kit/Sheet.svelte';
	import ExportLine from './ExportLine.svelte';
	import type { Editor } from './editor.svelte';

	let { editor, onclose }: { editor: Editor; onclose: () => void } = $props();
	onMount(() => {
		editor.loadExports();
	});
</script>

<Sheet title="Exports" {onclose}>
	<div class="grid gap-3">
		{#if !editor.exports.length}
			<p class="text-sm text-fg-2">Nothing exported yet.</p>
		{/if}
		<ul class="grid gap-2">
			{#each editor.exports as x (x.id)}
				<li class="rounded-card bg-raised p-2"><ExportLine export={x} dated oncancel={(job) => editor.cancelExport(job)} /></li>
			{/each}
		</ul>
	</div>
</Sheet>
