<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
What is done with one thing, as a menu, the phone's way (its `Menu` and `contextMenu`): opened from a ⋯ or a long press
(`anchor`, the control it hangs from), right under it or over it where there is no room below, kept on the screen. An
entry with a line before it starts a group; one with `entries` of its own opens them in place, as the phone's submenu.
It sits above everything (the browser's top layer), so a sheet or a scrolling panel doesn't clip it. Escape, a choice
or a tap outside closes it; the arrow keys go through its entries. -->
<script lang="ts" module>
	export type MenuEntry = {
		label: string;
		onclick?: () => void;
		disabled?: boolean;
		/** Deletes something: drawn in the danger colour. */
		danger?: boolean;
		/** A line before it: the first of a group. */
		divider?: boolean;
		/** Its own entries, opened in place under it. */
		entries?: { label: string; onclick: () => void }[];
	};
</script>

<script lang="ts">
	import { tick } from 'svelte';

	type Props = {
		/** The menu's name, for screen readers. */
		label: string;
		entries: MenuEntry[];
		/** The control it hangs from. */
		anchor: HTMLElement;
		onclose: () => void;
	};
	let { label, entries, anchor, onclose }: Props = $props();

	let list: HTMLElement;
	/** The entry whose own entries are open. */
	let sub = $state<string | null>(null);

	/** Under the anchor, its right edge with the anchor's, or over it where there is no room below; on the screen. */
	function place() {
		const a = anchor.getBoundingClientRect();
		const m = list.getBoundingClientRect();
		const left = Math.max(8, Math.min(innerWidth - m.width - 8, a.right - m.width));
		const below = a.bottom + 4;
		const top = below + m.height <= innerHeight - 8 ? below : Math.max(8, a.top - 4 - m.height);
		list.style.left = `${left}px`;
		list.style.top = `${top}px`;
	}

	// A submenu opened makes the list taller: placed again, so it stays on the screen.
	$effect(() => {
		void sub;
		tick().then(() => list && place());
	});

	function opened(el: HTMLElement) {
		list = el;
		el.showPopover?.();
		place();
		el.querySelector<HTMLButtonElement>('button:not([disabled])')?.focus();
	}

	function pick(onclick?: () => void) {
		onclose();
		onclick?.();
	}

	function key(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			onclose();
			anchor.focus();
			return;
		}
		if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
		e.preventDefault();
		const items = [...list.querySelectorAll<HTMLButtonElement>('button:not([disabled])')];
		const i = items.indexOf(document.activeElement as HTMLButtonElement);
		const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
		items[next]?.focus();
	}

	function outside(e: PointerEvent) {
		if (list?.contains(e.target as Node) || anchor.contains(e.target as Node)) return;
		onclose();
	}

	const item = 'flex min-h-control w-full items-center gap-2.5 rounded-control px-2.5 text-left hover:bg-raised focus-visible:bg-raised disabled:opacity-40';
</script>

<svelte:window onpointerdown={outside} onresize={onclose} />

<div
	popover="manual"
	role="menu"
	aria-label={label}
	tabindex="-1"
	class="fixed m-0 grid max-h-[80dvh] min-w-52 gap-0.5 overflow-y-auto rounded-card border border-line bg-panel p-1 text-sm text-fg shadow-lg"
	style="inset: auto"
	onkeydown={key}
	{@attach opened}
>
	{#each entries as e (e.label)}
		{#if e.divider}<div class="my-0.5 border-t border-line" role="separator"></div>{/if}
		{#if e.entries}
			<button type="button" role="menuitem" aria-haspopup="menu" aria-expanded={sub === e.label} disabled={e.disabled} class={item} onclick={() => (sub = sub === e.label ? null : e.label)}>
				<span class="flex-1">{e.label}</span><span class="text-fg-2 transition-transform {sub === e.label ? 'rotate-90' : ''}" aria-hidden="true">›</span>
			</button>
			{#if sub === e.label}
				<div class="grid gap-0.5 pl-3" role="group" aria-label={e.label}>
					{#each e.entries as s (s.label)}
						<button type="button" role="menuitem" class={item} onclick={() => pick(s.onclick)}>{s.label}</button>
					{/each}
				</div>
			{/if}
		{:else}
			<button type="button" role="menuitem" disabled={e.disabled} class="{item} {e.danger ? 'text-danger' : ''}" onclick={() => pick(e.onclick)}>{e.label}</button>
		{/if}
	{/each}
</div>
