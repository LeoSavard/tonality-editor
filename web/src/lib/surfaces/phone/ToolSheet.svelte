<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
The phone's tools: the open group — its name, what it holds, its tools as tabs — and one tool's controls (docs/UX-PLAN.md,
A3). Upright it sits between the photo and the tool strip, a third of the screen so the photo keeps more than half; its
handle is held, then dragged, to resize it (the owner's call), and a tap steps it small → medium → tall. On its side it
is the column beside the photo. -->
<script lang="ts">
	import Tabs from '$lib/ui/kit/Tabs.svelte';
	import Notices from '$lib/editor/Notices.svelte';
	import ToolPanel from '$lib/editor/ToolPanel.svelte';
	import { settings } from '$lib/settings';
	import type { ToolId } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';
	import type { Snippet } from 'svelte';

	let { ed, side = false, top }: { ed: Editor; side?: boolean; top?: Snippet } = $props();
	const group = $derived(ed.groupOf(ed.section));
	const tabs = $derived(group.tools.map((id) => ({ id, label: ed.sectionById(id).short })));
	// The hand holding the phone (Settings): the strip that always scrolls is on its side.
	let left = $state(false);
	settings().then((s) => (left = s.handedness === 'left'));
	// Upright, the curve takes the whole sheet, its own way back in its corner (the owner, 2026-11-20): a square as
	// wide as the screen never fitted under the tabs.
	const whole = $derived(!side && ed.section === 'curve');
	// The pad (Tone rendering) is square and takes what the sheet has, without scrolling: a swipe on it moves the marker.
	const fill = $derived(!side && ed.section === 'rendering');
	// The pad needs height the sliders don't: at the default 30 % it shrank to 120 px and its words ran together. Its
	// sheet is at least this tall (about 240 px of pad on a 390 × 844 phone); the height chosen for the rest is kept.
	const PAD_SHEET = 44;
</script>

<section
	class="flex min-h-0 flex-col bg-panel {side ? 'h-full' : ''}"
	style={side || ed.toolsHidden ? undefined : `height: ${fill ? Math.max(ed.sheet.vh ?? ed.SHEET_DEFAULT, PAD_SHEET) : (ed.sheet.vh ?? ed.SHEET_DEFAULT)}dvh`}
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
	{#if !ed.toolsHidden && whole}
		<div class="flex min-h-0 flex-1 flex-col px-4 pb-3">
			<Notices {ed} />
			{#key ed.section}<ToolPanel {ed} id={ed.section as ToolId} />{/key}
		</div>
	{:else if !ed.toolsHidden && fill}
		<div class="grid gap-1 px-4 pb-2"><h2 class="text-sm font-medium">{group.label}</h2></div>
		<div class="flex min-h-0 flex-1 flex-col px-4 pb-3">
			<Notices {ed} />
			{#key ed.section}<ToolPanel {ed} id={ed.section as ToolId} />{/key}
		</div>
	{:else if !ed.toolsHidden}
		<div class="grid gap-1 px-4 pb-2 {side ? 'pt-2' : ''}">
			<!-- The name alone: the tabs right under it are the tools (the owner, 2026-11-19). -->
			<h2 class="text-sm font-medium">{group.label}</h2>
			{#if tabs.length > 1}<Tabs label={group.label} items={tabs} selected={ed.section as ToolId} onselect={(id) => (ed.section = id)} />{/if}
		</div>
		<!-- A strip 40 px wide on the thumb's side, with nothing in it: a swipe there scrolls the tools and never moves
		     the curve, a colour wheel or a slider (the owner, 2026-11-20). A faint rule says what it is for. -->
		<div class="relative flex min-h-0 flex-1 flex-col">
			<div class="min-h-0 flex-1 overflow-y-auto overscroll-contain pb-3 {left ? 'pr-4 pl-10' : 'pr-10 pl-4'}">
				<div class="pb-2"><Notices {ed} /></div>
				{#key ed.section}<ToolPanel {ed} id={ed.section as ToolId} />{/key}
			</div>
			<span class="pointer-events-none absolute inset-y-3 w-0.5 rounded-full bg-line/70 {left ? 'left-[19px]' : 'right-[19px]'}" aria-hidden="true"></span>
		</div>
	{/if}
</section>
