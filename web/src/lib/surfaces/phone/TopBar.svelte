<!-- SPDX-License-Identifier: Apache-2.0
The phone's top bar: the way back, the photo's name with whether it is saved, and undo, redo and export — each 44 × 44
(docs/UX-PLAN.md, A3). Undo and redo are a thumb's reach from the photo; the tools are at the bottom. -->
<script lang="ts">
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import StatusLine from '$lib/editor/StatusLine.svelte';
	import { cameraLine } from '$lib/editor/photo-info';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

<header class="flex items-center gap-1 bg-panel px-1 pt-[env(safe-area-inset-top)]">
	<a href="/" class="grid min-h-11 min-w-11 shrink-0 place-items-center rounded-full text-fg" aria-label="Back to Tonalité" title="Back to Tonalité"><Icon name="back" /></a>
	<div class="min-w-0 flex-1 py-1">
		<p class="truncate text-sm text-fg" title={ed.meta ? `${ed.meta.fileName} · ${cameraLine(ed.meta.info)}` : undefined}>
			{ed.meta?.fileName ?? ''}{#if ed.session.copy}<span class="text-fg-2"> — {ed.session.copy.name}</span>{/if}
		</p>
		{#if ed.edit}<StatusLine {ed} />{/if}
	</div>
	<IconButton icon="undo" label="Undo" tone="over-photo" disabled={!ed.session.canUndo || ed.readOnly} onclick={() => ed.session.undo()} />
	<IconButton icon="redo" label="Redo" tone="over-photo" disabled={!ed.session.canRedo || ed.readOnly} onclick={() => ed.session.redo()} />
	<IconButton icon="export" label="Export" tone="over-photo" disabled={!ed.edit} onclick={() => (ed.exporting = true)} />
</header>
