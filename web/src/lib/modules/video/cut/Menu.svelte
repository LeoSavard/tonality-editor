<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A control that opens a menu, as the phone's page has them (its `Menu`s: the +, the ⋯, the speed and the fades): the
kit's control (the control height, a squircle; `pressed` as the kit's on state, `primary` as its one strong action),
its list under it or over it where there is no room below, kept on the screen. Escape, a choice or a tap outside closes
it; the arrow keys go through its entries. An entry with `checked` is one choice of several (the speed's, a fade's). -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { tick } from 'svelte';
	import CutIcon, { type CutIconName } from './CutIcon.svelte';

	export type Entry = { label: string; icon?: CutIconName; onclick: () => void; checked?: boolean; danger?: boolean; disabled?: boolean; hint?: string };
	type Props = {
		/** The control's name, for screen readers and as its tooltip. */
		label: string;
		entries: Entry[];
		/** What the control shows. */
		children: Snippet;
		pressed?: boolean;
		tone?: 'primary' | 'panel' | 'quiet';
		/** A square control (an icon alone). */
		square?: boolean;
		disabled?: boolean;
		testid?: string;
	};
	let { label, entries, children, pressed = false, tone = 'panel', square = false, disabled = false, testid }: Props = $props();

	let open = $state(false);
	let button: HTMLButtonElement;
	let list = $state<HTMLElement | null>(null);
	let at = $state<{ left: number; top: number } | null>(null);
	const radio = $derived(entries.some((e) => e.checked !== undefined));

	async function show() {
		open = true;
		at = null;
		await tick();
		if (!list) return;
		const b = button.getBoundingClientRect();
		const m = list.getBoundingClientRect();
		const gap = 6;
		const left = Math.max(8, Math.min(innerWidth - m.width - 8, b.left));
		const below = b.bottom + gap;
		const top = below + m.height <= innerHeight - 8 ? below : Math.max(8, b.top - gap - m.height);
		at = { left, top };
		(list.querySelector('[aria-checked="true"]') ?? list.querySelector('[role^="menuitem"]:not([disabled])'))?.closest('button')?.focus();
	}
	function close(refocus = true) {
		open = false;
		if (refocus) button?.focus();
	}
	function pick(e: Entry) {
		close();
		e.onclick();
	}
	function key(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.preventDefault();
			e.stopPropagation();
			close();
			return;
		}
		if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'Home' && e.key !== 'End') return;
		e.preventDefault();
		const items = [...(list?.querySelectorAll<HTMLButtonElement>('button:not([disabled])') ?? [])];
		const i = items.indexOf(document.activeElement as HTMLButtonElement);
		const next = e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (i + (e.key === 'ArrowDown' ? 1 : -1) + items.length) % items.length;
		items[next]?.focus();
	}
	function outside(e: PointerEvent) {
		if (!open || list?.contains(e.target as Node) || button?.contains(e.target as Node)) return;
		close(false);
	}
	const look = $derived(
		pressed || tone === 'primary'
			? 'border border-pick bg-pick-ground text-fg'
			: tone === 'quiet'
				? 'text-fg hover:bg-raised'
				: 'border border-line bg-raised text-fg'
	);
</script>

<svelte:window onpointerdown={outside} onresize={() => open && close(false)} />

<button
	bind:this={button}
	type="button"
	aria-haspopup="menu"
	aria-expanded={open}
	aria-label={label}
	title={label}
	data-testid={testid}
	{disabled}
	class="inline-flex min-h-control min-w-control shrink-0 items-center justify-center gap-1.5 rounded-control text-sm whitespace-nowrap active:scale-[0.97] disabled:opacity-40 {square ? '' : 'px-2.5'} {look}"
	onclick={() => (open ? close() : show())}
>
	{@render children()}
</button>

{#if open}
	<div
		bind:this={list}
		role="menu"
		aria-label={label}
		tabindex="-1"
		class="fixed z-50 grid min-w-44 gap-0.5 rounded-card border border-line bg-panel p-1 text-sm shadow-lg {at ? '' : 'invisible'}"
		style={at ? `left: ${at.left}px; top: ${at.top}px` : 'left: 0; top: 0'}
		onkeydown={key}
	>
		{#each entries as e (e.label)}
			<button
				type="button"
				role={radio ? 'menuitemradio' : 'menuitem'}
				aria-checked={radio ? !!e.checked : undefined}
				disabled={e.disabled}
				title={e.hint}
				class="flex min-h-control items-center gap-2.5 rounded-control px-2.5 text-left hover:bg-raised focus-visible:bg-raised disabled:opacity-40 {e.danger ? 'text-danger' : 'text-fg'}"
				onclick={() => pick(e)}
			>
				{#if radio}<span class="w-3 text-pick" aria-hidden="true">{e.checked ? '✓' : ''}</span>{/if}
				<span class="flex-1">{e.label}</span>
				{#if e.icon}<CutIcon name={e.icon} />{/if}
			</button>
		{/each}
	</div>
{/if}
