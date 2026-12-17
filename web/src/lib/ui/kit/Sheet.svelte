<!-- SPDX-License-Identifier: Apache-2.0
Part of Tonalité, by LeoSavard on GitHub: https://github.com/LeoSavard/tonality-editor
A sheet: a bottom sheet on a touch screen, a dialog beside the pointer's reach on a desktop (`wide`: one that lists
pictures, wider still on a wide screen). Modal; Escape, the close button and a tap outside close it; focus moves into
it on opening and back where it was on closing. Given an `anchor` (the ⓘ that opened it), on a desktop it is a popover
beside that control instead, kept on the screen. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import { onMount, tick } from 'svelte';
	import Icon from './Icon.svelte';

	type Props = { title: string; onclose: () => void; children: Snippet; wide?: boolean; anchor?: HTMLElement };
	let { title, onclose, children, wide = false, anchor }: Props = $props();
	let box: HTMLDivElement;
	const id = `sheet-${Math.random().toString(36).slice(2, 8)}`;

	/** Where the popover sits, beside its anchor; none, the usual sheet. Only with a mouse: a phone keeps its sheet. */
	let at = $state<{ left: number; top: number } | null>(null);
	const popover = $derived(!!anchor && matchMedia('(pointer: fine)').matches);
	/** Under the anchor, or over it where there is no room below, and never past the screen's edges. */
	function place() {
		if (!popover || !anchor) return;
		const a = anchor.getBoundingClientRect();
		const b = box.getBoundingClientRect();
		const m = 8;
		const left = Math.max(m, Math.min(innerWidth - b.width - m, a.left + a.width / 2 - b.width / 2));
		const below = a.bottom + m;
		const top = below + b.height <= innerHeight - m ? below : Math.max(m, a.top - m - b.height);
		at = { left, top };
	}

	onMount(() => {
		place();
		const before = document.activeElement as HTMLElement | null;
		tick().then(() => (box.querySelector('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])') as HTMLElement | null)?.focus());
		return () => before?.focus?.();
	});

	function key(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			onclose();
		}
		if (e.key !== 'Tab') return;
		// Focus stays inside while the sheet is open.
		const f = [...box.querySelectorAll<HTMLElement>('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')].filter((el) => !el.hasAttribute('disabled'));
		if (!f.length) return;
		if (e.shiftKey && document.activeElement === f[0]) (e.preventDefault(), f.at(-1)!.focus());
		else if (!e.shiftKey && document.activeElement === f.at(-1)) (e.preventDefault(), f[0].focus());
	}
</script>

<svelte:window onresize={place} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<!-- A popover leaves the screen as it is, and its border sets it apart from the panel it opens over. -->
<div class="fixed inset-0 z-50 flex items-end justify-center pointer-fine:items-center {popover ? '' : 'bg-ground/60'}" onclick={onclose}>
	<div
		bind:this={box}
		role="dialog"
		aria-modal="true"
		aria-labelledby={id}
		tabindex="-1"
		class="max-h-[85dvh] w-full overflow-y-auto rounded-t-card bg-panel p-4 pb-[max(1rem,env(safe-area-inset-bottom))] text-sm pointer-fine:rounded-card {wide ? 'pointer-fine:max-w-2xl pointer-fine:xl:max-w-5xl pointer-fine:2xl:max-w-7xl' : 'pointer-fine:max-w-md'} {popover ? 'fixed border border-line' : ''}"
		style={at ? `left: ${at.left}px; top: ${at.top}px` : undefined}
		onclick={(e) => e.stopPropagation()}
		onkeydown={key}
	>
		<div class="mb-3 flex items-center justify-between gap-3">
			<h2 {id} class="text-base font-medium">{title}</h2>
			<button type="button" class="grid min-h-control min-w-control place-items-center rounded-control text-fg-2 hover:bg-raised" aria-label="Close" onclick={onclose}><Icon name="close" /></button>
		</div>
		{@render children()}
	</div>
</div>
