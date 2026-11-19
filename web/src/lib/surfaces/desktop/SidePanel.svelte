<!-- SPDX-License-Identifier: Apache-2.0
The desktop's panel beside the photo: the photo's name and whether it is saved, undo, redo and export, the histogram with
its measures, how the photo is viewed, and every tool in the groups' order — a group's name over its tools, each tool a
section that folds (one level of folding, the owner's call; which are open is remembered per device). -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import Histogram from '$lib/ui/Histogram.svelte';
	import Readout from '$lib/ui/Readout.svelte';
	import Notices from '$lib/editor/Notices.svelte';
	import StatusLine from '$lib/editor/StatusLine.svelte';
	import ToolPanel from '$lib/editor/ToolPanel.svelte';
	import ViewControls from '$lib/editor/ViewControls.svelte';
	import { cameraLine } from '$lib/editor/photo-info';
	import { subtitle, type Tool, type ToolId } from '$lib/editor/catalog';
	import { SPACE_LABELS } from '$lib/settings';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();
</script>

{#snippet tool(t: Tool)}
	<details
		id="section-{t.id}"
		class="border-t border-line/60 py-1"
		open={ed.openSections.has(t.id) || (t.id === 'crop' && ed.cropOpen)}
		ontoggle={(e) => {
			const open = (e.currentTarget as HTMLDetailsElement).open;
			if (t.id === 'detail') ed.detailOpen = open;
			if (t.id === 'crop') ed.cropOpen = open;
			ed.rememberOpen(t.id, open);
		}}
	>
		<summary class="flex min-h-8 cursor-pointer items-center text-sm font-medium">{t.label}</summary>
		<div class="pt-2 pb-1">
			<!-- Sharpening and noise renders its loupe at full resolution: only while open. -->
			{#if t.id !== 'detail' || ed.detailOpen}<ToolPanel {ed} id={t.id as ToolId} />{/if}
		</div>
	</details>
{/snippet}

<aside class="flex min-h-0 w-80 shrink-0 flex-col bg-panel" aria-label="Editing tools">
	<header class="grid gap-2 px-4 pt-3 pb-2">
		<div class="flex items-start gap-2">
			<a href="/" class="-ml-2 grid min-h-8 min-w-8 shrink-0 place-items-center rounded-full text-fg hover:bg-raised" aria-label="Back to Sidecar" title="Back to Sidecar"><Icon name="back" /></a>
			<div class="min-w-0 flex-1">
				<p class="truncate text-sm text-fg">{ed.meta?.fileName ?? ''}{#if ed.session.copy}<span class="text-fg-2"> — {ed.session.copy.name}</span>{/if}</p>
				{#if ed.meta}<p class="truncate text-xs text-fg-2">{cameraLine(ed.meta.info)}</p>{/if}
				{#if ed.edit}<StatusLine {ed} />{/if}
			</div>
			<IconButton icon="panel" label="Hide the editing tools (H)" onclick={() => ed.setToolsHidden(true)} />
		</div>
		<div class="flex gap-2">
			<IconButton icon="undo" label="Undo" title="Undo (⌘Z)" disabled={!ed.session.canUndo || ed.readOnly} onclick={() => ed.session.undo()} />
			<IconButton icon="redo" label="Redo" title="Redo (⇧⌘Z)" disabled={!ed.session.canRedo || ed.readOnly} onclick={() => ed.session.redo()} />
			<Button class="ml-auto" disabled={!ed.edit} title="Export (E)" onclick={() => (ed.exporting = true)}>Export</Button>
		</div>
		<Notices {ed} />
	</header>

	<div class="min-h-0 flex-1 overflow-y-auto px-4 pb-3">
		<div class="grid gap-2 pb-2">
			<!-- Without WebGPU the server counts the histogram and paints the overlays into its preview; the measuring
			     tools still need the picture here. -->
			<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
				<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
			</div>
			{#if !ed.fallback}
				<details>
					<summary class="flex min-h-8 cursor-pointer items-center text-xs text-fg-2">Measure</summary>
					<Readout readings={ed.readings} probing={ed.probing} onprobe={(on) => (ed.probing = on)} probed={!!ed.probePoint} onclear={ed.clearProbe} title="{ed.meta?.fileName ?? 'photo'} · {SPACE_LABELS[ed.displaySpace]}" />
				</details>
			{/if}
			<ViewControls {ed} withLoupe />
		</div>

		{#each ed.groups as g (g.id)}
			{#if g.tools.length === 1}
				<section class="border-t border-line pt-1">
					{@render tool(ed.sectionById(g.tools[0]))}
				</section>
			{:else}
				<section class="border-t border-line pt-3 pb-1" aria-label={g.label}>
					<h2 class="text-xs font-semibold tracking-wide text-fg-2 uppercase">{g.label}</h2>
					<p class="pb-1 text-xs text-fg-2">{subtitle(g, ed.sections)}</p>
					{#each g.tools as id (id)}{@render tool(ed.sectionById(id))}{/each}
				</section>
			{/if}
		{/each}
		<button type="button" class="mt-3 min-h-8 text-xs text-fg-2 underline underline-offset-2" onclick={() => (ed.showShortcuts = true)}>Keyboard shortcuts (?)</button>
	</div>
</aside>
