<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The desktop's panel beside the photo: the photo's name and whether it is saved, undo, redo and export, and every tool in
the groups' order. Two levels (the owner's call, 2026-11-19): a group is a menu with a clear title and what it holds
under it, and folds when clicked; its tools are submenus, indented under it, each folding on its own. Which are open is
remembered per device, and so is the panel's width, which its inner edge drags, the arrow keys too (its left edge, or its right where Settings →
Hand puts it on the left); until it is dragged, it grows with the screen. The
histogram, Measure and the viewing aids are a fixed block under the header, as the original build has them: the tools
scroll beneath it, so no open tool pushes them out of reach. -->
<script lang="ts">
	import Button from '$lib/ui/kit/Button.svelte';
	import IconButton from '$lib/ui/kit/IconButton.svelte';
	import Icon from '$lib/ui/kit/Icon.svelte';
	import Notices from '$lib/editor/Notices.svelte';
	import Chip from '$lib/ui/kit/Chip.svelte';
	import Info from '$lib/ui/kit/Info.svelte';
	import Histogram from '$lib/ui/Histogram.svelte';
	import Readout from '$lib/ui/Readout.svelte';
	import ProofControls from '$lib/modules/proof/ProofControls.svelte';
	import { hasModule } from '$lib/modules';
	import { SPACE_LABELS } from '$lib/settings';
	import StatusLine from '$lib/editor/StatusLine.svelte';
	import ToolPanel from '$lib/editor/ToolPanel.svelte';
	import { cameraLine } from '$lib/editor/photo-info';
	import { subtitle, type GroupId, type Tool, type ToolId } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';
	import { page } from '$app/state';
	import { backHref, backLabel } from '$lib/editor/back';

	/** `left`: the panel is at the screen's left (Settings → Hand), its inner edge, the one dragged, its right. */
	let { ed, left = false }: { ed: Editor; left?: boolean } = $props();

	// ---------- the groups that are open, remembered per device
	const GROUPS_KEY = 'tonality.openGroups';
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

	// ---------- the panel's width, dragged by its inner edge
	const WIDTH_KEY = 'tonality.panelWidth';
	const MIN = 280;
	let vw = $state(innerWidth);
	const max = () => Math.max(MIN, Math.min(720, Math.round(vw * 0.6)));
	/** The width it starts at until it is dragged: wider on a wide screen, 18 % of it between 320 and 480 px. */
	const usual = $derived(Math.min(480, Math.max(320, Math.round(vw * 0.18))));
	/** The width dragged to, remembered per device; none, the usual width. */
	let width = $state<number | null>(
		(() => {
			try {
				const v = Number(localStorage.getItem(WIDTH_KEY));
				if (v >= MIN) return v;
			} catch {
				// The usual width.
			}
			return null;
		})()
	);
	const shown = $derived(Math.min(width ?? usual, max()));
	let dragging = $state(false);
	function keep() {
		try {
			if (width === null) localStorage.removeItem(WIDTH_KEY);
			else localStorage.setItem(WIDTH_KEY, String(Math.round(width)));
		} catch {
			// The width lasts as long as the page.
		}
	}
	/** Back to the usual width, which follows the screen's again. */
	function reset() {
		width = null;
		keep();
	}
	function down(e: PointerEvent) {
		(e.currentTarget as Element).setPointerCapture(e.pointerId);
		dragging = true;
	}
	function move(e: PointerEvent) {
		if (!dragging) return;
		width = Math.min(max(), Math.max(MIN, left ? e.clientX : vw - e.clientX));
	}
	function up() {
		if (!dragging) return;
		dragging = false;
		keep();
	}
	function key(e: KeyboardEvent) {
		const step = e.shiftKey ? 64 : 16;
		// The arrow towards the photo widens the panel, whichever side it is on.
		if (e.key === (left ? 'ArrowRight' : 'ArrowLeft')) width = Math.min(max(), shown + step);
		else if (e.key === (left ? 'ArrowLeft' : 'ArrowRight')) width = Math.max(MIN, shown - step);
		else if (e.key === 'Home') width = null;
		else return;
		e.preventDefault();
		keep();
	}

	// ---------- a fold opened low in the panel is brought into view
	let scroller: HTMLDivElement;
	/** The fold whose title was just clicked: only it is scrolled to, never one the panel reopens as it loads. */
	let clicked: HTMLDetailsElement | null = null;
	function clickedTitle(e: MouseEvent) {
		clicked = (e.currentTarget as HTMLElement).parentElement as HTMLDetailsElement;
	}
	/** Scrolls the tools just far enough to show the fold opened, never past its title. */
	function reveal(d: HTMLDetailsElement) {
		if (clicked !== d) return;
		clicked = null;
		if (!d.open) return;
		const behavior: ScrollBehavior = matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth';
		const bring = () => {
			const box = scroller.getBoundingClientRect();
			const r = d.getBoundingClientRect();
			const by = Math.min(r.bottom - box.bottom, r.top - box.top);
			if (by > 1) scroller.scrollBy({ top: by, behavior });
		};
		requestAnimationFrame(bring);
		// Again once what the fold fetches has come in (History's versions, the masks): it may have grown.
		setTimeout(bring, 400);
	}

	/** The photos (the folder the photo was chosen in), or the clip whose grade this still is (module `video`). */
	const back = $derived(backHref(page.url, hasModule(ed.capabilities, 'video')));

	/**
	 * A group opened by a click opens its tool too — the one last chosen in it, else its first — so a tool is one click
	 * away rather than two nested folds (docs/UX-REVIEW-2.md). Not when one of its tools is open already.
	 */
	function openingGroup(e: MouseEvent, id: GroupId) {
		const group = (e.currentTarget as HTMLElement).parentElement as HTMLDetailsElement;
		if (group.open || group.querySelector('details[open]')) return;
		const g = ed.groups.find((x) => x.id === id);
		const tool = g && (document.getElementById(`section-${ed.toolFor(g)}`) as HTMLDetailsElement | null);
		if (tool) tool.open = true;
	}
</script>

{#snippet tool(t: Tool, nested: boolean)}
	<details
		id="section-{t.id}"
		class="group/t {nested ? 'border-t border-line/60 py-0.5 first:border-t-0' : 'border-t border-line py-1'}"
		open={ed.openSections.has(t.id) || (t.id === 'crop' && ed.cropOpen)}
		ontoggle={(e) => {
			const open = (e.currentTarget as HTMLDetailsElement).open;
			if (t.id === 'detail') ed.detailOpen = open;
			if (t.id === 'crop') ed.cropOpen = open;
			ed.rememberOpen(t.id, open);
			reveal(e.currentTarget as HTMLDetailsElement);
		}}
	>
		<!-- The chevron is drawn (\`before:\`), so the summary's text is the tool's name alone. -->
		<summary
			onclick={(e) => { clickedTitle(e); if (!((e.currentTarget as HTMLElement).parentElement as HTMLDetailsElement).open) ed.rememberTool(t.id); }}
			class="flex min-h-8 cursor-pointer list-none items-center gap-1.5 before:inline-block before:w-3 before:text-fg-2 before:transition-transform before:content-['›'] group-open/t:before:rotate-90 {nested ? 'text-sm font-medium text-fg' : 'text-base font-semibold text-fg'}">{t.label}</summary>
		<div class="pt-1 pb-2 pl-1.5">
			<!-- Sharpening and noise renders its loupe at full resolution: only while open. -->
			{#if t.id !== 'detail' || ed.detailOpen}<ToolPanel {ed} id={t.id as ToolId} />{/if}
		</div>
	</details>
{/snippet}

<svelte:window bind:innerWidth={vw} />

<aside class="relative flex min-h-0 shrink-0 flex-col bg-panel" style="width: {shown}px" aria-label="Editing tools">
	<!-- The inner edge (the left, or the right where the panel is on the left): drag it, or focus it and use the arrow
	     keys, to make the panel wider or narrower. -->
	<!-- WAI-ARIA's window splitter: a focusable separator with a value is a widget, which Svelte's check doesn't know. -->
	<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
	<div
		class="group/edge absolute inset-y-0 {left ? '-right-1' : '-left-1'} z-10 w-2 cursor-col-resize touch-none outline-none hover:bg-line focus-visible:bg-fg/40 {dragging ? 'bg-fg/40' : ''}"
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
		ondblclick={reset}
	>
		<!-- The grip: shown where the pointer or the keyboard is on the edge, so it reads as something to drag. -->
		<span class="pointer-events-none absolute top-1/2 left-1/2 h-10 w-1 -translate-x-1/2 -translate-y-1/2 rounded-full bg-fg-2 transition-opacity group-hover/edge:opacity-100 group-focus-visible/edge:opacity-100 {dragging ? 'opacity-100' : 'opacity-0'}" aria-hidden="true"></span>
	</div>
	<!-- minmax(0, …): the column is the panel's width, so a long name or camera line is cut short, never widens it. -->
	<header class="grid grid-cols-[minmax(0,1fr)] gap-2 px-4 pt-3 pb-2">
		<div class="flex items-start gap-2">
			<a href={back} class="-ml-2 grid min-h-8 min-w-8 shrink-0 place-items-center rounded-full text-fg hover:bg-raised" aria-label={backLabel(back)} title={backLabel(back)}><Icon name="back" /></a>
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
			{#if ed.lookCopied && !ed.readOnly}<IconButton icon="paste" label="Paste look" show title="Paste the look from {ed.lookCopied.from} (⌘V)" disabled={!ed.edit} onclick={() => ed.pasteLook()} />{/if}
			<!-- The previous and next photo of the folder or list it was opened from; ← → and [ ] too. -->
			{#if ed.inList}
				<IconButton icon="previous" label="Previous photo" title="Previous photo (← or [)" class="ml-auto" disabled={!ed.previousPhoto || ed.stepping} onclick={() => ed.step(-1)} />
				<IconButton icon="next" label="Next photo" title="Next photo (→ or ])" disabled={!ed.nextPhoto || ed.stepping} onclick={() => ed.step(1)} />
			{/if}
			<Button class={ed.inList ? '' : 'ml-auto'} disabled={!ed.edit} title="Export (E)" onclick={() => (ed.exporting = true)}>Export</Button>
		</div>
		<Notices {ed} />
	</header>

	<!-- The histogram and how the photo is viewed: fixed, the tools scroll below. -->
	<div class="shrink-0 border-b border-line px-4 pb-2">
		<!-- Without WebGPU the server counts the histogram and paints the overlays into its preview
		     (`tonality_worker::overlays`); the measuring tools still need the picture here. -->
		<div class="transition-opacity {ed.painting ? 'opacity-30' : ''}" title={ed.painting ? 'Paused while painting' : undefined}>
			<Histogram data={ed.histogram} clipHigh={ed.clipHigh} clipLow={ed.clipLow} ontoggle={(w) => { if (w === 'high') ed.clipHigh = !ed.clipHigh; else ed.clipLow = !ed.clipLow; ed.schedule(); }} />
		</div>
		{#if !ed.fallback}
			<details class="mt-1">
				<summary class="flex min-h-6 cursor-pointer items-center text-xs text-fg-2">Measure</summary>
				<div class="mt-1">
					<Readout readings={ed.readings} probing={ed.probing} onprobe={(on) => (ed.probing = on)} probed={!!ed.probePoint} onclear={ed.clearProbe} title="{ed.meta?.fileName ?? 'photo'} · {SPACE_LABELS[ed.displaySpace]}" />
				</div>
			</details>
		{/if}
		<div class="mt-1 flex flex-wrap items-center justify-between gap-2">
			<div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Viewing aids">
				<Chip pressed={ed.peaking} onclick={() => { ed.peaking = !ed.peaking; ed.schedule(); }}>Focus peaking</Chip>
				<!-- Without WebGPU: no peaking on the subject alone nor soft proof, which only the GPU here draws. -->
				{#if !ed.fallback && ed.peaking && ed.modelMasks && ed.maskSet?.names.includes('subject')}
					<Chip pressed={ed.peakSubject} title="Peak only on the subject: is the subject sharp?" onclick={() => { ed.peakSubject = !ed.peakSubject; ed.applyPeaking(); }}>Subject</Chip>
				{/if}
				<Chip pressed={ed.loupeOver} title="The detail at full resolution, over the photo (Z opens Sharpening and noise's own)" onclick={() => (ed.loupeOver = !ed.loupeOver)}>Loupe</Chip>
				{#if !ed.fallback && hasModule(ed.capabilities, 'proof')}
					<Chip pressed={ed.proofView.on} title="Soft proof: how the photo will look printed through a printer profile, and what the print can't hold" onclick={() => { ed.proofView.on = !ed.proofView.on; ed.schedule(true); }}>Soft proof</Chip>
				{/if}
				<Chip pressed={ed.split} title="The compared version — as shot until you choose one in History — left of a line you can drag, the edit right of it" onclick={() => ed.setSplit(!ed.split)}>Split</Chip>
				{#if ed.cameraOffered}
					<Chip pressed={ed.showCamera} title="The camera's own rendering beside the edit" onclick={() => { ed.showCamera = !ed.showCamera; if (ed.showCamera) ed.split = false; ed.schedule(); }}>Camera's rendering</Chip>
				{/if}
				{#if ed.meta?.info.afPoint}
					<Chip pressed={ed.showAfPoint} onclick={() => (ed.showAfPoint = !ed.showAfPoint)}>AF point</Chip>
				{/if}
			</div>
			<!-- "Output", not "Display": the space decides the export as well as the screen. -->
			<div class="flex items-center gap-1" role="radiogroup" aria-label="Viewing and exporting in" title="The colour space the photo is shown and exported in">
				<span class="pr-0.5 text-xs text-muted">Output</span>
				{#each ['srgb', 'display-p3'] as const as sp (sp)}
					<Chip checked={ed.displaySpace === sp} title="View and export in {SPACE_LABELS[sp]}" onclick={() => ed.setOutputSpace(sp)}>{sp === 'srgb' ? 'sRGB' : 'P3'}</Chip>
				{/each}
				<Info term="colour-space" label="sRGB and Display P3" />
			</div>
		</div>
		{#if ed.cameraOffered}
			<div class="mt-1 flex flex-wrap items-center gap-1.5">
				<Chip disabled={ed.matching || ed.readOnly} title="Set this photo's look — tone rendering, tone curve, saturation, colour grading and the mixer — to match the camera's own rendering; crop, lens, detail and masks are kept" onclick={() => ed.matchToCamera()}>{ed.matching ? 'Matching…' : 'Match the camera'}</Chip>
				<Info term="match-camera" label="Match the camera" />
				{#if ed.matchNote}<span class="text-xs text-fg-2" role="status">{ed.matchNote}</span>{/if}
			</div>
		{/if}
		{#if ed.proofView.on && !ed.fallback && hasModule(ed.capabilities, 'proof')}<div class="mt-1"><ProofControls value={ed.proofView.options} onchange={ed.setProof} /></div>{/if}
	</div>

	<div bind:this={scroller} class="min-h-0 flex-1 overflow-y-auto pr-4 pb-3 pl-3">
		{#each ed.groups as g (g.id)}
			{#if g.tools.length === 1}
				<!-- A group of one tool is that tool: a menu with nothing under it to tell apart. -->
				{@render tool(ed.sectionById(g.tools[0]), false)}
			{:else}
				<details
					id="group-{g.id}"
					class="group/g border-t border-line py-1"
					open={openGroups.has(g.id) || g.tools.some((id) => ed.openSections.has(id))}
					ontoggle={(e) => {
						rememberGroup(g.id, (e.currentTarget as HTMLDetailsElement).open);
						reveal(e.currentTarget as HTMLDetailsElement);
					}}
				>
					<summary onclick={(e) => { clickedTitle(e); openingGroup(e, g.id); }} class="flex min-h-10 cursor-pointer list-none items-start gap-1.5 py-1 before:inline-block before:w-3 before:text-fg-2 before:transition-transform before:content-['›'] before:mt-0.5 group-open/g:before:rotate-90">
						<span class="grid">
							<span class="text-base font-semibold text-fg">{g.label}</span>
							<span class="text-xs text-fg-2">{subtitle(g, ed.sections)}</span>
						</span>
					</summary>
					<!-- The group's tools, set in under it: a rule and an indent say whose they are. -->
					<div class="mt-0.5 ml-1 border-l border-line pl-2">
						{#each g.tools as id (id)}{@render tool(ed.sectionById(id), true)}{/each}
					</div>
				</details>
			{/if}
		{/each}
		<button type="button" class="mt-3 min-h-8 text-xs text-fg-2 underline underline-offset-2" onclick={() => (ed.showShortcuts = true)}>Keyboard shortcuts (?)</button>
	</div>
</aside>
