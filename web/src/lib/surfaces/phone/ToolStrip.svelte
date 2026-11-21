<!-- SPDX-License-Identifier: Apache-2.0
The phone's tool strip, at the bottom where the thumb is (docs/UX-PLAN.md, A3): one entry per group, an icon and its
word. Tapping a group opens it; tapping the open one puts the tools away and gives the photo the screen. Upright it is a
row; on its side, a column at the screen's edge. -->
<script lang="ts">
	import Icon, { type IconName } from '$lib/ui/kit/Icon.svelte';
	import { subtitle } from '$lib/editor/catalog';
	import type { Editor } from '$lib/editor/editor.svelte';

	let { ed, vertical = false }: { ed: Editor; vertical?: boolean } = $props();
	const current = $derived(ed.groupOf(ed.section));
</script>

<nav
	class="flex shrink-0 bg-panel {vertical ? 'flex-col overflow-y-auto pr-[env(safe-area-inset-right)]' : 'justify-around overflow-x-auto pb-[env(safe-area-inset-bottom)]'}"
	aria-label="Tools"
>
	{#each ed.groups as g (g.id)}
		{@const on = current.id === g.id && !ed.toolsHidden}
		<button
			type="button"
			aria-pressed={on}
			aria-label={g.label}
			title={subtitle(g, ed.sections) || g.label}
			class="flex min-h-14 min-w-0 flex-1 flex-col items-center justify-center gap-0.5 px-0.5 text-[0.6875rem] {on ? 'text-fg' : 'text-fg-2'}"
			onclick={() => (on ? ed.setToolsHidden(true) : ed.setToolsHidden(false, current.id === g.id ? ed.section : g.tools[0]))}
		>
			<span class="grid h-7 w-10 place-items-center rounded-full {on ? 'bg-fg text-ground' : ''}"><Icon name={g.id as IconName} /></span>
			<span class="max-w-full truncate tracking-tight">{g.short ?? g.label}</span>
		</button>
	{/each}
</nav>
