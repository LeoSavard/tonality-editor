<!-- SPDX-License-Identifier: Apache-2.0
The desktop's panel beside the photo: the photo's name and whether it is saved, undo, redo and export, and every tool in
the groups' order. Two levels (the owner's call, 2026-11-19): a group is a menu with a clear title and what it holds
under it, and folds when clicked; its tools are submenus, indented under it, each folding on its own. Which are open is
remembered per device, and so is the panel's width, which its left edge drags (the arrow keys move it too). The
histogram and the viewing aids are over the photo (`OnPhoto.svelte`), so no open tool pushes them out of reach. -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import Notices from '$lib/editor/Notices.svelte';
	import StatusLine from '$lib/editor/StatusLine.svelte';
	import ToolPanel from '$lib/editor/ToolPanel.svelte';
	import { cameraLine } from '$lib/editor/photo-info';
	import { subtitle, type GroupId, type Tool, type ToolId } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed }: { ed: Editor } = $props();

	// ---------- the groups that are open, remembered per device
	const GROUPS_KEY = 'sidecar.openGroups';
	const openGroups = $state(
		(() => {
			try {
				const v = JSON.parse(localStorage.getItem(GROUPS_KEY) ?? 'null');
				if (Array.isArray(v)) return new Set<string>(v);
			} catch {
				// Nothing remembered: the defaults.
			}
			return new Set<string>(['light', 'colour']);
		})()
	);
	function rememberGroup(id: GroupId, open: boolean) {
		if (open) openGroups.add(id);
		else openGroups.delete(id);
		try {
			localStorage.setItem(GROUPS_KEY, JSON.stringify([...openGroups]));
		} catch {
			// Remembered for this page only.
		}
	}

	// ---------- the panel's width, dragged by its left edge
	const WIDTH_KEY = 'sidecar.panelWidth';
	const MIN = 280;
	const max = () => Math.max(MIN, Math.min(720, Math.round(innerWidth * 0.6)));
	let width = $state(
		(() => {
			try {
				const v = Number(localStorage.getItem(WIDTH_KEY));
				if (v >= MIN) return v;
			} catch {
				// The usual width.
			}
			return 320;
		})()
	);
	const shown = $derived(Math.min(width, max()));
	let dragging = $state(false);
	function keep() {
		try {
			localStorage.setItem(WIDTH_KEY, String(Math.round(width)));
		} catch {
			// The width lasts as long as the page.
		}
	}
	function down(e: PointerEvent) {
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		dragging = true;
	}
	function move(e: PointerEvent) {
		if (!dragging) return;
		width = Math.min(max(), Math.max(MIN, innerWidth - e.clientX));
	}
	function up() {
		if (!dragging) return;
		dragging = false;
		keep();
	}
	function key(e: KeyboardEvent) {
		const step = e.shiftKey ? 64 : 16;
		if (e.key === 'ArrowLeft') width = Math.min(max(), shown + step);
		else if (e.key === 'ArrowRight') width = Math.max(MIN, shown - step);
		else if (e.key === 'Home') width = 320;
		else return;
		e.preventDefault();
		keep();
	}
</script>

{#snippet tool(t: Tool, nested: boolean)}
	<details
		id="section-{t.id}"
		class="group/t {nested ? 'py-0.5' : 'border-t border-line py-1'}"
		open={ed.openSections.has(t.id) || (t.id === 'crop' && ed.cropOpen)}
		ontoggle={(e) => {
			const open = (e.currentTarget as HTMLDetailsElement).open;
			if (t.id === 'detail') ed.detailOpen = open;
			if (t.id === 'crop') ed.cropOpen = open;
			ed.rememberOpen(t.id, open);
		}}
	>
		<!-- The chevron is drawn (\`before:\`), so the summary's text is the tool's name alone. -->
		<summary class="flex min-h-8 cursor-pointer list-none items-center gap-1.5 before:inline-block before:w-3 before:text-fg-2 before:transition-transform before:content-['›'] group-open/t:before:rotate-90 {nested ? 'text-sm text-fg' : 'text-base font-semibold text-fg'}">{t.label}</summary>
		<div class="pt-2 pb-2 {nested ? 'pl-[1.125rem]' : 'pl-[1.125rem]'}">
			<!-- Sharpening and noise renders its loupe at full resolution: only while open. -->
			{#if t.id !== 'detail' || ed.detailOpen}<ToolPanel {ed} id={t.id as ToolId} />{/if}
		</div>
	</details>
{/snippet}

<aside class="relative flex min-h-0 shrink-0 flex-col bg-panel" style="width: {shown}px" aria-label="Editing tools">
	<!-- The left edge: drag it, or focus it and use the arrow keys, to make the panel wider or narrower. -->
	<!-- WAI-ARIA's window splitter: a focusable separator with a value is a widget, which Svelte's check doesn't know. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="absolute inset-y-0 -left-1 z-10 w-2 cursor-col-resize touch-none outline-none hover:bg-line focus-visible:bg-fg/40 {dragging ? 'bg-fg/40' : ''}"
		role="separator"
		aria-orientation="vertical"
		aria-label="Width of the tools panel: drag, or use the arrow keys"
		aria-valuemin={MIN}
		aria-valuemax={max()}
		aria-valuenow={shown}
		tabindex="0"
		title="Drag to change the panel's width"
		onpointerdown={down}
		onpointermove={move}
		onpointerup={up}
		onpointercancel={up}
		onkeydown={key}
		ondblclick={() => ((width = 320), keep())}
	></div>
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
		{#each ed.groups as g (g.id)}
			{#if g.tools.length === 1}
				<!-- A group of one tool is that tool: a menu with nothing under it to tell apart. -->
				{@render tool(ed.sectionById(g.tools[0]), false)}
			{:else}
				<details
					id="group-{g.id}"
					class="group/g border-t border-line py-1"
					open={openGroups.has(g.id) || g.tools.some((id) => ed.openSections.has(id))}
					ontoggle={(e) => rememberGroup(g.id, (e.currentTarget as HTMLDetailsElement).open)}
				>
					<summary class="flex min-h-10 cursor-pointer list-none items-start gap-1.5 py-1 before:inline-block before:w-3 before:text-fg-2 before:transition-transform before:content-['›'] before:mt-0.5 group-open/g:before:rotate-90">
						<span class="grid">
							<span class="text-base font-semibold text-fg">{g.label}</span>
							<span class="text-xs text-fg-2">{subtitle(g, ed.sections)}</span>
						</span>
					</summary>
					<!-- The group's tools, set in under it: a rule and an indent say whose they are. -->
					<div class="mt-1 ml-1.5 border-l border-line pl-3">
						{#each g.tools as id (id)}{@render tool(ed.sectionById(id), true)}{/each}
					</div>
				</details>
			{/if}
		{/each}
		<button type="button" class="mt-3 min-h-8 text-xs text-fg-2 underline underline-offset-2" onclick={() => (ed.showShortcuts = true)}>Keyboard shortcuts (?)</button>
	</div>
</aside>
