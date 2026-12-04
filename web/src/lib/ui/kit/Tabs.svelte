<!-- SPDX-License-Identifier: Apache-2.0
Originally published by GitHub user LeoSavard (https://github.com/LeoSavard/tonality-editor).
Tabs: one of a few views of the same place (a group's tools). Arrow keys move between them, as WAI-ARIA's tabs pattern
has it; the control height (docs/STYLE.md). The row scrolls rather than squeezes, and fades where tabs are hidden. -->
<script lang="ts" generics="T extends string">
	import { fade } from './fade';
	type Props = { label: string; items: { id: T; label: string }[]; selected: T; onselect: (id: T) => void };
	let { label, items, selected, onselect }: Props = $props();
	let list: HTMLDivElement;

	function key(e: KeyboardEvent) {
		const i = items.findIndex((t) => t.id === selected);
		const next = e.key === 'ArrowRight' ? i + 1 : e.key === 'ArrowLeft' ? i - 1 : e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : null;
		if (next === null) return;
		e.preventDefault();
		const t = items[(next + items.length) % items.length];
		onselect(t.id);
		(list.querySelector(`[data-tab="${t.id}"]`) as HTMLElement | null)?.focus();
	}
</script>

<div bind:this={list} class="-my-1 flex gap-1 overflow-x-auto overflow-y-hidden overscroll-contain py-1 [scrollbar-width:none]" role="tablist" aria-label={label} tabindex="-1" onkeydown={key} {@attach fade}>
	{#each items as t (t.id)}
		<button
			type="button"
			role="tab"
			data-tab={t.id}
			aria-selected={selected === t.id}
			tabindex={selected === t.id ? 0 : -1}
			class="min-h-control shrink-0 rounded-control border px-3 text-sm {selected === t.id ? 'border-pick bg-pick-ground text-fg' : 'border-transparent text-fg-2'}"
			onclick={() => onselect(t.id)}>{t.label}</button
		>
	{/each}
</div>
