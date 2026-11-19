<!-- SPDX-License-Identifier: Apache-2.0
Tabs: one of a few views of the same place (a group's tools). Arrow keys move between them, as WAI-ARIA's tabs pattern
has it; 44 tall on touch, 32 with a mouse. -->
<script lang="ts" generics="T extends string">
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

<div bind:this={list} class="flex gap-1 overflow-x-auto" role="tablist" aria-label={label} tabindex="-1" onkeydown={key}>
	{#each items as t (t.id)}
		<button
			type="button"
			role="tab"
			data-tab={t.id}
			aria-selected={selected === t.id}
			tabindex={selected === t.id ? 0 : -1}
			class="min-h-11 shrink-0 rounded-full px-3 text-sm pointer-fine:min-h-8 {selected === t.id ? 'bg-raised text-fg' : 'text-fg-2'}"
			onclick={() => onselect(t.id)}>{t.label}</button
		>
	{/each}
</div>
