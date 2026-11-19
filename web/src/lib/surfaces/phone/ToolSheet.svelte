<!-- SPDX-License-Identifier: Apache-2.0
The phone's tools: the open group — its name, what it holds, its tools as tabs — and one tool's controls (docs/UX-PLAN.md,
A3). Upright it sits between the photo and the tool strip, a third of the screen so the photo keeps more than half; its
handle is held, then dragged, to resize it (the owner's call), and a tap steps it small → medium → tall. On its side it
is the column beside the photo. -->
<script lang="ts">
	import Tabs from '$lib/ui/kit/Tabs.svelte';
	import Notices from '$lib/editor/Notices.svelte';
	import ToolPanel from '$lib/editor/ToolPanel.svelte';
	import { subtitle, type ToolId } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';
	import type { Snippet } from 'svelte';

	let { ed, side = false, top }: { ed: Editor; side?: boolean; top?: Snippet } = $props();
	const group = $derived(ed.groupOf(ed.section));
	const tabs = $derived(group.tools.map((id) => ({ id, label: ed.sectionById(id).short })));
	const sub = $derived(subtitle(group, ed.sections));
</script>

<section
	class="flex min-h-0 flex-col bg-panel {side ? 'h-full' : ''}"
	style={side || ed.toolsHidden ? undefined : `height: ${ed.sheet.vh ?? ed.SHEET_DEFAULT}dvh`}
	aria-label={group.label}
>
	{@render top?.()}
	{#if !side && !ed.toolsHidden}
		<!-- Hold, then drag: a press on the handle arms it (it lights up), and only then does moving resize the panel,
		     so a swipe that starts here by accident changes nothing (owner's call). A tap steps its height. -->
		<div
			class="flex h-6 shrink-0 touch-none items-center justify-center"
			role="separator"
			aria-orientation="horizontal"
			aria-label="Panel height: tap to change it, or press and hold, then drag"
			onpointerdown={ed.sheetDown}
			onpointermove={ed.sheetMove}
			onpointerup={ed.sheetUp}
			onpointercancel={ed.sheetUp}
		>
			<span class="h-1 w-10 rounded-full transition-colors {ed.sheet.armed ? 'bg-fg' : 'bg-line'}"></span>
		</div>
	{/if}
	{#if !ed.toolsHidden}
		<div class="grid gap-1 px-4 pb-2 {side ? 'pt-2' : ''}">
			<div class="flex items-baseline gap-2">
				<h2 class="text-sm font-medium">{group.label}</h2>
				{#if sub}<p class="truncate text-xs text-fg-2">{sub}</p>{/if}
			</div>
			{#if tabs.length > 1}<Tabs label={group.label} items={tabs} selected={ed.section as ToolId} onselect={(id) => (ed.section = id)} />{/if}
		</div>
		<div class="min-h-0 flex-1 overflow-y-auto overscroll-contain px-4 pb-3">
			<div class="pb-2"><Notices {ed} /></div>
			{#key ed.section}<ToolPanel {ed} id={ed.section as ToolId} />{/key}
		</div>
	{/if}
</section>
