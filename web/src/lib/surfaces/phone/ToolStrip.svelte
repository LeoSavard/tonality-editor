<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
The phone's tool strip, at the bottom where the thumb is (docs/STYLE.md, "The tool strip"): one entry per group, 64 px
wide, a 22 px icon and its word. The row scrolls rather than squeezing every group in, and fades at the edge where
groups are hidden (the owner, 2026-12-01). Tapping a group opens it on the tool last chosen in it (remembered per
device), so Mixer or Retouch is one tap after the first time; tapping the open one puts the tools away and gives the
photo the screen. Upright it is a row; on its side, a column at the screen's edge. -->
<script lang="ts">
	import Icon, { type IconName } from '$lib/ui/kit/Icon.svelte';
	import { fade } from '$lib/ui/kit/fade';
	import { subtitle } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';

	/** `left`: on its side, the column is at the left edge (Settings → Hand), clear of the notch's inset there. */
	let { ed, vertical = false, left = false }: { ed: Editor; vertical?: boolean; left?: boolean } = $props();
	const current = $derived(ed.groupOf(ed.section));
</script>

<nav
	class="flex shrink-0 bg-strip [scrollbar-width:none] {vertical ? `flex-col touch-pan-y overflow-x-hidden overflow-y-auto overscroll-contain ${left ? 'pl-[env(safe-area-inset-left)]' : 'pr-[env(safe-area-inset-right)]'}` : 'touch-pan-x overflow-x-auto overflow-y-hidden overscroll-contain pb-[env(safe-area-inset-bottom)]'}"
	aria-label="Tools"
	data-fade={vertical ? 'vertical' : undefined}
	{@attach fade}
>
	{#each ed.groups as g (g.id)}
		{@const on = current.id === g.id && !ed.toolsHidden}
		<button
			type="button"
			aria-pressed={on}
			aria-label={g.label}
			title={subtitle(g, ed.sections) || g.label}
			class="flex h-[60px] w-16 shrink-0 flex-col items-center justify-center gap-1 text-[13px] leading-4 after:content-none {on ? 'text-fg' : 'text-fg-2'}"
			onclick={() => (on ? ed.setToolsHidden(true) : ed.setToolsHidden(false, current.id === g.id ? ed.section : ed.toolFor(g)))}
		>
			<span class="grid h-8 w-12 place-items-center rounded-control border {on ? 'border-pick bg-pick-ground' : 'border-transparent'}"><Icon name={g.id as IconName} class="size-[22px]" /></span>
			<span class="max-w-full truncate px-0.5">{g.short ?? g.label}</span>
		</button>
	{/each}
</nav>
