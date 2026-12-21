<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The editor laid out for the screen it is on (docs/UX-PLAN.md, A3): a phone upright (top bar, photo, the open tool, the
tool strip at the bottom), a phone on its side (photo, the tools in a column beside it, the strip at the edge), or a
desktop (photo and the side panel). One grid, and the photo is always the same element in it: the GPU draws into that
canvas for the editor's whole life, so turning a phone moves the chrome around it, never the photo itself. -->
<script lang="ts">
	import PhotoView from '$lib/editor/PhotoView.svelte';
	import ShortcutsSheet from '$lib/editor/ShortcutsSheet.svelte';
	import ExportSheet from '$lib/ui/ExportSheet.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import TopBar from './phone/TopBar.svelte';
	import ToolStrip from './phone/ToolStrip.svelte';
	import ToolSheet from './phone/ToolSheet.svelte';
	import OnPhoto from './phone/OnPhoto.svelte';
	import SidePanel from './desktop/SidePanel.svelte';
	import type { Editor } from '$lib/editor/editor.svelte';
	import { settings } from '$lib/settings';

	let { ed }: { ed: Editor } = $props();
	// The hand (Settings → Hand): the tools are on its side, on a phone on its side (the column and the strip, as the
	// iPhone app has them) and on a tablet or a desktop (the panel) alike, so every layout is the same way round.
	// Upright, the sheet is under the photo, and only its scrolling strip changes side.
	let left = $state(false);
	settings().then((s) => (left = s.handedness === 'left'));
	const grid = $derived(
		ed.layout === 'desktop'
			? left
				? 'grid-cols-[auto_1fr] grid-rows-[1fr] [grid-template-areas:"side_photo"]'
				: 'grid-cols-[1fr_auto] grid-rows-[1fr] [grid-template-areas:"photo_side"]'
			: ed.layout === 'landscape'
				? left
					? 'grid-cols-[auto_17rem_minmax(0,1fr)] grid-rows-[minmax(0,1fr)] [grid-template-areas:"strip_side_photo"]'
					: 'grid-cols-[minmax(0,1fr)_17rem_auto] grid-rows-[minmax(0,1fr)] [grid-template-areas:"photo_side_strip"]'
				: // minmax(0, …): a row that scrolls (the tool strip, tabs) must not widen the page to its full length.
					'grid-cols-[minmax(0,1fr)] grid-rows-[auto_minmax(0,1fr)_auto_auto] [grid-template-areas:"top""photo""side""strip"]'
	);
</script>

<svelte:head><title>{ed.meta?.fileName ?? 'Tonalité'}{ed.session.copy ? ` — ${ed.session.copy.name}` : ''}</title></svelte:head>
<svelte:window onkeydown={ed.keydown} />

<div class="grid h-dvh overflow-hidden bg-ground text-fg select-none [-webkit-touch-callout:none] {grid}" data-layout={ed.layout}>
	{#if ed.layout === 'phone'}
		<div class="[grid-area:top]"><TopBar {ed} /></div>
	{/if}
	<main class="relative min-h-0 min-w-0 [grid-area:photo]">
		<PhotoView {ed}>
			{#snippet controls()}
				{#if ed.layout !== 'desktop'}<OnPhoto {ed} />{/if}
				{#if ed.layout === 'desktop' && ed.toolsHidden && ed.edit && ed.meta}
					<!-- Tools put away on a desktop: a strip of the groups over the photo brings them back. -->
					<nav class="absolute bottom-3 left-1/2 flex max-w-[calc(100%-1.5rem)] -translate-x-1/2 gap-1 overflow-x-auto rounded-full bg-panel p-1" aria-label="Tools">
						{#each ed.groups as g (g.id)}
							<button type="button" class="min-h-8 shrink-0 rounded-full px-3 text-xs text-fg-2 hover:bg-raised" aria-label={g.label} onclick={() => ed.setToolsHidden(false, ed.toolFor(g))}>{g.label}</button>
						{/each}
						<button type="button" class="grid min-h-8 min-w-8 place-items-center rounded-full text-fg-2 hover:bg-raised" aria-label="Show the editing tools (H)" title="Show the editing tools (H)" onclick={() => ed.setToolsHidden(false)}><Icon name="panel" /></button>
					</nav>
				{/if}
			{/snippet}
		</PhotoView>
	</main>
	{#if ed.edit && ed.meta}
		{#if ed.layout === 'desktop'}
			{#if !ed.toolsHidden}<div class="flex min-h-0 [grid-area:side]"><SidePanel {ed} {left} /></div>{/if}
		{:else if ed.layout === 'landscape'}
			<div class="flex min-h-0 flex-col [grid-area:side]">
				<ToolSheet {ed} side>
					{#snippet top()}<TopBar {ed} />{/snippet}
				</ToolSheet>
			</div>
			<div class="flex [grid-area:strip]"><ToolStrip {ed} vertical {left} /></div>
		{:else}
			<div class="flex min-h-0 flex-col [grid-area:side]"><ToolSheet {ed} /></div>
			<div class="[grid-area:strip]"><ToolStrip {ed} /></div>
		{/if}
	{/if}
</div>

{#if ed.showShortcuts}<ShortcutsSheet onclose={() => (ed.showShortcuts = false)} />{/if}
{#if ed.exporting}<ExportSheet assetKey={ed.editKey} colorSpace={ed.displaySpace} prepare={() => ed.session.prepareExport()} onclose={() => (ed.exporting = false)} />{/if}
