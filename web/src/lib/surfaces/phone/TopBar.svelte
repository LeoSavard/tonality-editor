<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The phone's top bar, 48 px under the safe area (docs/STYLE.md): the way back, the photo's name with whether it is saved,
and undo, redo and export as quiet icon buttons of the control height, with Paste before them while a look is copied. Undo and redo are a thumb's reach from the photo;
the tools are at the bottom. -->
<script lang="ts">
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import StatusLine from '$lib/editor/StatusLine.svelte';
	import { cameraLine } from '$lib/editor/photo-info';
	import type { Editor } from '$lib/editor/editor.svelte';
	import { page } from '$app/state';
	import { backHref, backLabel } from '$lib/editor/back';

	let { ed }: { ed: Editor } = $props();

	/** Home, or the clip whose grade this still is (module `video`). */
	const back = $derived(backHref(page.url));
</script>

<header class="flex min-h-12 items-center gap-1 bg-panel px-1 pt-[env(safe-area-inset-top)]">
	<a href={back} class="grid min-h-control min-w-control shrink-0 place-items-center rounded-control text-fg" aria-label={backLabel(back)} title={backLabel(back)}><Icon name="back" class="size-[18px]" /></a>
	<div class="min-w-0 flex-1">
		<p class="truncate text-sm leading-5 text-fg" title={ed.meta ? `${ed.meta.fileName} · ${cameraLine(ed.meta.info)}` : undefined}>
			{ed.meta?.fileName ?? ''}{#if ed.session.copy}<span class="text-fg-2"> — {ed.session.copy.name}</span>{/if}
		</p>
		{#if ed.edit}<StatusLine {ed} />{/if}
	</div>
	{#if ed.lookCopied && !ed.readOnly}<IconButton icon="paste" label="Paste the look from {ed.lookCopied.from}" tone="quiet" disabled={!ed.edit} onclick={() => ed.pasteLook()} />{/if}
	<IconButton icon="undo" label="Undo" tone="quiet" disabled={!ed.session.canUndo || ed.readOnly} onclick={() => ed.session.undo()} />
	<IconButton icon="redo" label="Redo" tone="quiet" disabled={!ed.session.canRedo || ed.readOnly} onclick={() => ed.session.redo()} />
	<IconButton icon="export" label="Export" tone="quiet" disabled={!ed.edit} onclick={() => (ed.exporting = true)} />
</header>
